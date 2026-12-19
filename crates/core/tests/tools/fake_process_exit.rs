// Records that the process would have ended, instead of ending the test run.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tinypane_core::platform::process_exit::ProcessExit;

/// Only stops a hang: the machine may be saturated, so no test asserts that something was fast.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Shared {
    exits: Mutex<Vec<Instant>>,
    changed: Condvar,
}

/// Notes when the Core would have ended the process and returns. Clones share one state, so a
/// test keeps a clone while the Core owns the other.
#[derive(Clone, Default)]
pub struct FakeProcessExit {
    shared: Arc<Shared>,
}

impl FakeProcessExit {
    fn lock(&self) -> MutexGuard<'_, Vec<Instant>> {
        self.shared
            .exits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// When each call of `exit_now` came, oldest first.
    pub fn exits(&self) -> Vec<Instant> {
        self.lock().clone()
    }

    /// Waits for the first exit and gives its time; fails the test after the limit.
    pub fn wait_for_exit(&self) -> Instant {
        let deadline = Instant::now() + WAIT_LIMIT;
        let mut exits = self.lock();
        while exits.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "the process was not ended within {WAIT_LIMIT:?}"
            );
            exits = self
                .shared
                .changed
                .wait_timeout(exits, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        exits[0]
    }
}

impl ProcessExit for FakeProcessExit {
    fn exit_now(&self) {
        self.lock().push(Instant::now());
        self.shared.changed.notify_all();
    }
}
