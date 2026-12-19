// Lets a test send the PC to sleep and wake it.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tinypane_core::platform::power_events::{PowerEventSubscription, PowerEvents};
use tinypane_core::types::power::{PowerEvent, PowerEventHandler};

/// Only stops a hang: a held unsubscribing that nobody releases ends after it.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    handler: Option<PowerEventHandler>,
    is_subscribing_failing: bool,
    is_unsubscribing_held: bool,
    /// Handler calls that have not returned yet.
    running_call_count: usize,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Never touches Windows: the test is the only source of Power events. Clones share one state,
/// so a test keeps a clone while the Core owns the other.
#[derive(Clone, Default)]
pub struct FakePowerEvents {
    shared: Arc<Shared>,
}

impl FakePowerEvents {
    /// A source whose `subscribe` is an error.
    pub fn new_failing() -> FakePowerEvents {
        let power_events = FakePowerEvents::default();
        power_events.shared.lock().is_subscribing_failing = true;
        power_events
    }

    /// Calls the handler on this thread, with no lock held, and returns when it returns. Does
    /// nothing while nobody is subscribed.
    pub fn send(&self, event: PowerEvent) {
        let handler = {
            let mut state = self.shared.lock();
            let handler = state.handler.clone();
            if handler.is_some() {
                state.running_call_count += 1;
            }
            handler
        };
        if let Some(handler) = handler {
            let _call = RunningCall(&self.shared);
            handler(event);
        }
    }

    pub fn is_subscribed(&self) -> bool {
        self.shared.lock().handler.is_some()
    }

    /// A call of `send` is inside the handler right now.
    pub fn is_handler_running(&self) -> bool {
        self.shared.lock().running_call_count > 0
    }

    /// From now on dropping the subscription blocks, and `is_subscribed` stays true meanwhile.
    pub fn hold_unsubscribing(&self) {
        self.shared.lock().is_unsubscribing_held = true;
    }

    pub fn release_unsubscribing(&self) {
        self.shared.lock().is_unsubscribing_held = false;
        self.shared.changed.notify_all();
    }
}

/// Ends a handler call also when the handler panics, so no unsubscribing waits for it for ever.
struct RunningCall<'a>(&'a Shared);

impl Drop for RunningCall<'_> {
    fn drop(&mut self) {
        self.0.lock().running_call_count -= 1;
        self.0.changed.notify_all();
    }
}

struct FakeSubscription {
    shared: Arc<Shared>,
}

impl PowerEventSubscription for FakeSubscription {}

impl Drop for FakeSubscription {
    /// Waits for a handler call that is running and for a hold, as Windows may.
    fn drop(&mut self) {
        let deadline = Instant::now() + WAIT_LIMIT;
        let mut state = self.shared.lock();
        while state.running_call_count > 0 || state.is_unsubscribing_held {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        state.handler = None;
    }
}

impl PowerEvents for FakePowerEvents {
    fn subscribe(&self, handler: PowerEventHandler) -> io::Result<Box<dyn PowerEventSubscription>> {
        let mut state = self.shared.lock();
        if state.is_subscribing_failing {
            return Err(io::Error::other(
                "the fake Power events cannot be subscribed",
            ));
        }
        state.handler = Some(handler);
        Ok(Box::new(FakeSubscription {
            shared: Arc::clone(&self.shared),
        }))
    }
}
