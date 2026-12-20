// Runs a whole Core with its message loop on a thread of its own.

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tinypane_core::engine::core_start::{
    CoreError, claim_data_folder, start_core_with_quit_deadline,
};
use tinypane_core::engine::quit::QuitRequester;
use tinypane_core::features::screen::screen_thread::ScreenHandle;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::platform::CorePlatform;
use tinypane_core::types::engine::EngineHandle;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::fake_platform::build_fake_platform;
use crate::tools::fake_power_events::FakePowerEvents;
use crate::tools::fake_process_exit::FakeProcessExit;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated, so no test asserts that something was fast.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

/// So only a real hang reaches the limit.
const ONE_HOUR: Duration = Duration::from_secs(3600);

/// What the Core's thread hands over before it calls `run`.
struct Handles {
    simulated_screen: SimulatedScreen,
    screen: ScreenHandle,
    engine: EngineHandle,
    quit_requester: QuitRequester,
}

/// A Core on the Simulated screen with fakes for Windows, started and run on one thread of its
/// own: that thread is the main thread of this Core, and the test is Windows and the menu.
///
/// Ends on drop: every hold is released, the message loop is stopped and the thread is joined,
/// so a failing test leaves no thread behind.
pub struct RunningCoreHarness {
    simulated_screen: SimulatedScreen,
    screen: ScreenHandle,
    engine: EngineHandle,
    quit_requester: QuitRequester,
    tray_icon: FakeTrayIcon,
    power_events: FakePowerEvents,
    process_exit: FakeProcessExit,
    ended: mpsc::Receiver<Result<(), CoreError>>,
    thread: Option<JoinHandle<()>>,
    // After the thread, so the folder outlives the Core.
    _data_folder: Option<TempDataFolder>,
}

impl RunningCoreHarness {
    /// A Data folder of its own and a quit deadline of one hour, so only a real hang reaches it.
    /// Returns when the Tray icon is added, its first view is shown and the Screen is idle.
    pub fn start() -> RunningCoreHarness {
        let data_folder = TempDataFolder::create();
        let path = data_folder.path().join("data");
        let mut harness = RunningCoreHarness::start_in(&path, ONE_HOUR);
        harness._data_folder = Some(data_folder);
        harness
    }

    /// The folder belongs to the test, so a second start can use it. Fails the test when the
    /// Core does not start.
    pub fn start_in(data_folder_path: &Path, quit_deadline: Duration) -> RunningCoreHarness {
        let tray_icon = FakeTrayIcon::default();
        let power_events = FakePowerEvents::default();
        let process_exit = FakeProcessExit::default();
        let platform = CorePlatform {
            tray_icon: Arc::new(tray_icon.clone()),
            power_events: Box::new(power_events.clone()),
            process_exit: Arc::new(process_exit.clone()),
            ..build_fake_platform(false)
        };
        let options = StartOptions {
            subcommand: Subcommand::RunCore,
            data_folder_path: Some(data_folder_path.to_path_buf()),
            is_screen_simulated: true,
            simulated_screen_actions: Vec::new(),
            ignored_screen_value: None,
        };
        let (handles_sender, handles_receiver) = mpsc::channel();
        let (ended_sender, ended) = mpsc::channel();
        let thread = thread::spawn(move || {
            let claimed =
                claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
            let running =
                start_core_with_quit_deadline(claimed, &options, &platform, quit_deadline).unwrap();
            let handles = Handles {
                simulated_screen: running
                    .simulated_screen()
                    .expect("the Core has no Simulated screen")
                    .clone(),
                screen: running.screen().clone(),
                engine: running.engine().clone(),
                quit_requester: running.quit_requester().clone(),
            };
            let _ = handles_sender.send(handles);
            let _ = ended_sender.send(running.run());
        });
        let handles = handles_receiver
            .recv_timeout(WAIT_LIMIT)
            .expect("the Core did not start in time");
        let harness = RunningCoreHarness {
            simulated_screen: handles.simulated_screen,
            screen: handles.screen,
            engine: handles.engine,
            quit_requester: handles.quit_requester,
            tray_icon,
            power_events,
            process_exit,
            ended,
            thread: Some(thread),
            _data_folder: None,
        };
        harness.tray_icon.wait_until_added();
        harness.tray_icon.wait_for_view_count(1);
        assert!(
            harness.screen.wait_until_idle(WAIT_LIMIT),
            "the Screen was not idle in time"
        );
        harness
    }

    pub fn simulated_screen(&self) -> &SimulatedScreen {
        &self.simulated_screen
    }

    pub fn screen(&self) -> &ScreenHandle {
        &self.screen
    }

    /// For a test that sends the Engine a message of its own.
    pub fn engine(&self) -> &EngineHandle {
        &self.engine
    }

    pub fn tray_icon(&self) -> &FakeTrayIcon {
        &self.tray_icon
    }

    pub fn process_exit(&self) -> &FakeProcessExit {
        &self.process_exit
    }

    pub fn power_events(&self) -> &FakePowerEvents {
        &self.power_events
    }

    pub fn quit_requester(&self) -> &QuitRequester {
        &self.quit_requester
    }

    /// `run` has not returned.
    pub fn is_running(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    /// What `run` returned; fails the test after the limit. Call it once.
    pub fn wait_for_end(&mut self) -> Result<(), CoreError> {
        self.ended
            .recv_timeout(WAIT_LIMIT)
            .expect("run did not return in time")
    }
}

impl Drop for RunningCoreHarness {
    fn drop(&mut self) {
        self.simulated_screen.set_write_hang(false);
        self.tray_icon.release_shows();
        self.power_events.release_unsubscribing();
        self.quit_requester.end_message_loop();
        if let Some(thread) = self.thread.take() {
            // A Core that still hangs is left to end with the test process; a panic here would
            // abort a test that is already failing.
            let deadline = Instant::now() + WAIT_LIMIT;
            while !thread.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}
