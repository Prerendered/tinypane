// Runs a whole Core inside a test and ends it afterwards.

use std::fs;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::settings::SETTINGS_FILE_NAME;
use tinypane_core::engine::core_start::{CoreError, RunningCore, claim_data_folder, start_core};
use tinypane_core::features::screen::screen_thread::ScreenHandle;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::platform::CorePlatform;
use tinypane_core::types::engine::EngineHandle;
use tinypane_core::types::screen::ScreenStatus;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::fake_platform::build_fake_platform;
use crate::tools::fake_power_events::FakePowerEvents;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::temp_data_folder::TempDataFolder;

static PANICKING_TESTS: Mutex<()> = Mutex::new(());

/// A Core claimed and started on this thread, without a log and without its message loop.
///
/// Shuts down on drop, so a failing test leaves no Engine thread and no instance lock behind.
pub struct CoreHarness {
    running: Option<RunningCore>,
    tray_icon: FakeTrayIcon,
    power_events: FakePowerEvents,
    // Declared after the Core, so the Data folder outlives it.
    _data_folder: Option<TempDataFolder>,
}

impl CoreHarness {
    /// Claims the Data folder of `options` and starts the Engine. The options must carry a path:
    /// the default folder is never reached from a test.
    ///
    /// Fails the test when the options do not choose the Simulated screen: no test may start a
    /// Core on the real Screen.
    pub fn start(options: &StartOptions) -> Result<CoreHarness, CoreError> {
        assert!(
            options.is_screen_simulated,
            "a test must not start a Core on the real Screen"
        );
        let tray_icon = FakeTrayIcon::default();
        let power_events = FakePowerEvents::default();
        let platform = CorePlatform {
            tray_icon: Arc::new(tray_icon.clone()),
            power_events: Box::new(power_events.clone()),
            ..build_fake_platform(false)
        };
        let claimed = claim_data_folder(options, platform.data_folder_locator.as_ref())?;
        let running = start_core(claimed, options, &platform)?;
        Ok(CoreHarness {
            running: Some(running),
            tray_icon,
            power_events,
            _data_folder: None,
        })
    }

    /// A Core on the Simulated screen, with a Data folder of its own.
    pub fn start_with_simulated_screen() -> CoreHarness {
        CoreHarness::start_in_new_data_folder(None)
    }

    /// Like `start_with_simulated_screen`, with `settings_json` as the content of
    /// `settings.json` before the Core reads it.
    pub fn start_with_settings(settings_json: &str) -> CoreHarness {
        CoreHarness::start_in_new_data_folder(Some(settings_json))
    }

    fn start_in_new_data_folder(settings_json: Option<&str>) -> CoreHarness {
        let data_folder = TempDataFolder::create();
        if let Some(settings_json) = settings_json {
            let folder_path = data_folder.path().join("data");
            fs::create_dir_all(&folder_path).unwrap();
            fs::write(folder_path.join(SETTINGS_FILE_NAME), settings_json).unwrap();
        }
        let options = StartOptions {
            subcommand: Subcommand::RunCore,
            data_folder_path: Some(data_folder.path().join("data")),
            is_screen_simulated: true,
            simulated_screen_actions: Vec::new(),
            ignored_screen_value: None,
        };
        let mut harness = CoreHarness::start(&options).unwrap();
        harness._data_folder = Some(data_folder);
        harness
    }

    /// The fake Tray icon the Core shows its views on. The harness never runs the message loop,
    /// so the icon is never added; the views are recorded all the same.
    pub fn tray_icon(&self) -> &FakeTrayIcon {
        &self.tray_icon
    }

    /// The source of Power events the Core subscribed to; the test sends sleep and wake-up.
    pub fn power_events(&self) -> &FakePowerEvents {
        &self.power_events
    }

    pub fn engine(&self) -> &EngineHandle {
        self.running.as_ref().unwrap().engine()
    }

    pub fn screen(&self) -> &ScreenHandle {
        self.running.as_ref().unwrap().screen()
    }

    /// Fails the test when the Core has no Simulated screen.
    pub fn simulated_screen(&self) -> &SimulatedScreen {
        self.running
            .as_ref()
            .unwrap()
            .simulated_screen()
            .expect("the Core has no Simulated screen")
    }

    /// Fails the test with the last status it saw when the Screen status is not `expected`
    /// within `timeout`.
    pub fn wait_for_screen_status(&self, expected: &ScreenStatus, timeout: Duration) {
        wait_for_handle_status(self.screen(), expected, timeout);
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

/// Asks the handle for its status every 10 ms until it is `expected`; a hang fails the test
/// with the last status instead of waiting for ever.
pub fn wait_for_handle_status(handle: &ScreenHandle, expected: &ScreenStatus, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let status = handle.screen_status();
        if status == *expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the screen status never became {expected:?}; the last one was {status:?}"
        );
        thread::sleep(Duration::from_millis(10));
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
