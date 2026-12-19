// Lets a test send the PC to sleep and wake it.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tinypane_core::platform::power_events::{PowerEventSubscription, PowerEvents};
use tinypane_core::types::power::{PowerEvent, PowerEventHandler};

#[derive(Default)]
struct State {
    handler: Option<PowerEventHandler>,
    is_subscribing_failing: bool,
}

/// Never touches Windows: the test is the only source of Power events. Clones share one state,
/// so a test keeps a clone while the Core owns the other.
#[derive(Clone, Default)]
pub struct FakePowerEvents {
    state: Arc<Mutex<State>>,
}

impl FakePowerEvents {
    /// A source whose `subscribe` is an error.
    pub fn new_failing() -> FakePowerEvents {
        let power_events = FakePowerEvents::default();
        power_events.lock().is_subscribing_failing = true;
        power_events
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Calls the handler on this thread, with no lock held, and returns when it returns. Does
    /// nothing while nobody is subscribed.
    pub fn send(&self, event: PowerEvent) {
        let handler = self.lock().handler.clone();
        if let Some(handler) = handler {
            handler(event);
        }
    }

    pub fn is_subscribed(&self) -> bool {
        self.lock().handler.is_some()
    }
}

struct FakeSubscription {
    state: Arc<Mutex<State>>,
}

impl PowerEventSubscription for FakeSubscription {}

impl Drop for FakeSubscription {
    fn drop(&mut self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .handler = None;
    }
}

impl PowerEvents for FakePowerEvents {
    fn subscribe(&self, handler: PowerEventHandler) -> io::Result<Box<dyn PowerEventSubscription>> {
        let mut state = self.lock();
        if state.is_subscribing_failing {
            return Err(io::Error::other(
                "the fake Power events cannot be subscribed",
            ));
        }
        state.handler = Some(handler);
        Ok(Box::new(FakeSubscription {
            state: Arc::clone(&self.state),
        }))
    }
}
