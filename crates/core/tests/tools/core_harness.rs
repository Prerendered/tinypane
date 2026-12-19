// Runs a whole Core inside a test and ends it afterwards.

use std::sync::{Mutex, MutexGuard};

use tinypane_core::engine::core_start::{CoreError, RunningCore, claim_data_folder, start_core};
use tinypane_core::types::engine::EngineHandle;
use tinypane_core::types::start_options::StartOptions;

use crate::tools::fake_platform::build_forbidden_locator;

static PANICKING_TESTS: Mutex<()> = Mutex::new(());

/// A Core claimed and started on this thread, without a log and without its message loop.
///
/// Shuts down on drop, so a failing test leaves no Engine thread and no instance lock behind.
pub struct CoreHarness {
    running: Option<RunningCore>,
}

impl CoreHarness {
    /// Claims the Data folder of `options` and starts the Engine. The options must carry a path:
    /// the default folder is never reached from a test.
    pub fn start(options: &StartOptions) -> Result<CoreHarness, CoreError> {
        let locator = build_forbidden_locator();
        let claimed = claim_data_folder(options, locator.as_ref())?;
        let running = start_core(claimed)?;
        Ok(CoreHarness {
            running: Some(running),
        })
    }

    pub fn engine(&self) -> &EngineHandle {
        self.running.as_ref().unwrap().engine()
    }

    pub fn shut_down(mut self) -> Result<(), CoreError> {
        self.running.take().unwrap().shut_down()
    }
}

impl Drop for CoreHarness {
    fn drop(&mut self) {
        if let Some(running) = self.running.take() {
            let _ = running.shut_down();
        }
    }
}

/// Held by every test that panics on purpose or replaces the process-wide panic hook.
///
/// The hook is shared by all test threads, so a test that counts the log events of its own
/// panic would otherwise see the event of another test's hook.
pub fn lock_panicking_tests() -> MutexGuard<'static, ()> {
    PANICKING_TESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
