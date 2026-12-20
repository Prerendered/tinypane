// Covers starting and shutting down the Core.

use std::error::Error;
use std::fmt;
use std::future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::quit::QUIT_DEADLINE;
use tinypane_core::constants::screen::DARK_SCREEN_METHOD;
use tinypane_core::engine::core_start::{
    CoreError, claim_data_folder, format_exit_reason, run_engine_thread, start_core,
    start_core_with_quit_deadline,
};
use tinypane_core::engine::quit::QuitRequester;
use tinypane_core::features::screen::screen_thread::ScreenHandle;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::platform::{CorePlatform, MessageLoop, MessageLoopStopper};
use tinypane_core::types::engine::{EngineMessage, EngineStopped};
use tinypane_core::types::quit::QuitReason;
use tinypane_core::types::screen::DarkScreenMethod;
use tinypane_core::types::settings::Settings;
use tinypane_core::types::start_options::{StartOptions, Subcommand};
use tokio::sync::oneshot;

use crate::tools::core_harness::CoreHarness;
use crate::tools::fake_platform::{RecordingLocator, build_fake_platform, build_forbidden_locator};
use crate::tools::fake_power_events::FakePowerEvents;
use crate::tools::fake_process_exit::FakeProcessExit;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::log_capture::capture_logs;
use crate::tools::temp_data_folder::TempDataFolder;

const WAIT_LIMIT: Duration = Duration::from_secs(30);

fn build_options(data_folder_path: Option<PathBuf>) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path,
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    }
}

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Starts a Core on a thread of its own, the one that calls `run`, and reports how `run` ended.
/// `before_run` is given the stopper and decides how the loop is stopped.
fn run_core_and_wait(
    data_folder_path: &Path,
    before_run: impl FnOnce(tinypane_core::platform::MessageLoopStopper) + Send + 'static,
) -> Result<(), CoreError> {
    let options = build_options(Some(data_folder_path.to_path_buf()));
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let locator = build_forbidden_locator();
        let claimed = claim_data_folder(&options, locator.as_ref()).unwrap();
        let running = start_core(claimed, &options, &build_fake_platform(false)).unwrap();
        before_run(running.stopper());
        let _ = sender.send(running.run());
    });
    receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("run did not return in time")
}

#[test]
fn locator_is_not_asked_when_the_options_give_a_path() {
    let temp = TempDataFolder::create();
    let given = temp.path().join("given");
    let (locator, ask_count) = RecordingLocator::new(temp.path().join("default"));

    let claimed = claim_data_folder(&build_options(Some(given.clone())), &locator).unwrap();

    assert_eq!(ask_count.load(Ordering::SeqCst), 0);
    assert_eq!(claimed.data_folder().path(), given.as_path());
    assert!(!temp.path().join("default").exists());
}

#[test]
fn locator_is_asked_once_without_a_path_and_its_path_is_used() {
    let temp = TempDataFolder::create();
    let default = temp.path().join("default");
    let (locator, ask_count) = RecordingLocator::new(default.clone());

    let claimed = claim_data_folder(&build_options(None), &locator).unwrap();

    assert_eq!(ask_count.load(Ordering::SeqCst), 1);
    assert_eq!(claimed.data_folder().path(), default.as_path());
    assert!(default.is_dir());
}

#[test]
fn claiming_a_held_folder_says_already_running_and_names_the_folder() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    let locator = build_forbidden_locator();
    let _first = claim_data_folder(&build_options(Some(path.clone())), locator.as_ref()).unwrap();

    let error = claim_data_folder(&build_options(Some(path.clone())), locator.as_ref())
        .err()
        .unwrap();

    assert!(matches!(error, CoreError::AlreadyRunning { .. }));
    assert_eq!(
        error.to_string(),
        format!(
            "TinyPane is already running with the data folder {}",
            path.display()
        )
    );
}

#[test]
fn run_returns_after_another_thread_stops_the_loop() {
    let temp = TempDataFolder::create();

    let result = run_core_and_wait(&temp.path().join("data"), |stopper| {
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            stopper.stop();
        });
    });

    assert!(result.is_ok());
}

#[test]
fn run_returns_when_the_loop_was_stopped_before_run() {
    let temp = TempDataFolder::create();

    let result = run_core_and_wait(&temp.path().join("data"), |stopper| stopper.stop());

    assert!(result.is_ok());
}

#[test]
fn run_releases_the_instance_lock_when_it_returns() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    run_core_and_wait(&path, |stopper| stopper.stop()).unwrap();

    let locator = build_forbidden_locator();
    let claimed = claim_data_folder(&build_options(Some(path)), locator.as_ref());

    assert!(claimed.is_ok());
}

#[test]
fn running_engine_answers_get_settings_with_the_loaded_settings() {
    let temp = TempDataFolder::create();
    let locator = build_forbidden_locator();
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, locator.as_ref()).unwrap();
    let running = start_core(claimed, &options, &build_fake_platform(false)).unwrap();

    let settings = build_runtime().block_on(running.engine().get_settings());

    assert_eq!(settings, Ok(Settings::default()));
    running.shut_down().unwrap();
}

#[test]
fn shut_down_returns_while_a_cloned_handle_is_alive_and_the_clone_then_gets_engine_stopped() {
    let temp = TempDataFolder::create();
    let locator = build_forbidden_locator();
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, locator.as_ref()).unwrap();
    let running = start_core(claimed, &options, &build_fake_platform(false)).unwrap();
    let clone = running.engine().clone();
    let (sender, receiver) = mpsc::channel();

    thread::spawn(move || {
        let _ = sender.send(running.shut_down());
    });

    receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("shut_down did not return while a clone was alive")
        .unwrap();
    let (reply, _reply_receiver) = tokio::sync::oneshot::channel();
    let result = build_runtime().block_on(clone.send(EngineMessage::GetSettings { reply }));
    assert_eq!(result, Err(EngineStopped));
    assert_eq!(
        build_runtime().block_on(clone.get_settings()),
        Err(EngineStopped)
    );
}

#[test]
fn shut_down_releases_the_instance_lock() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    let locator = build_forbidden_locator();
    let options = build_options(Some(path.clone()));
    let claimed = claim_data_folder(&options, locator.as_ref()).unwrap();
    let running = start_core(claimed, &options, &build_fake_platform(false)).unwrap();
    running.shut_down().unwrap();

    let claimed_again = claim_data_folder(&build_options(Some(path)), locator.as_ref());

    assert!(claimed_again.is_ok());
}

fn start_simulated_core(temp: &TempDataFolder) -> tinypane_core::engine::core_start::RunningCore {
    let locator = build_forbidden_locator();
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, locator.as_ref()).unwrap();
    start_core(claimed, &options, &build_fake_platform(false)).unwrap()
}

#[test]
fn a_simulated_core_has_its_simulated_screen_and_the_port_is_open_when_the_screen_is_idle() {
    let temp = TempDataFolder::create();
    let running = start_simulated_core(&temp);

    assert!(running.screen().wait_until_idle(WAIT_LIMIT));

    let screen = running.simulated_screen().expect("no Simulated screen");
    assert!(screen.is_port_open());
    running.shut_down().unwrap();
}

#[test]
fn shut_down_closes_the_simulated_screens_port() {
    let temp = TempDataFolder::create();
    let running = start_simulated_core(&temp);
    assert!(running.screen().wait_until_idle(WAIT_LIMIT));
    let screen = running.simulated_screen().unwrap().clone();

    running.shut_down().unwrap();

    assert!(!screen.is_port_open());
}

#[test]
fn a_running_core_prints_its_name_only_when_debugged() {
    let temp = TempDataFolder::create();
    let running = start_simulated_core(&temp);

    let text = format!("{running:?}");

    assert_eq!(text, "RunningCore { .. }");
    running.shut_down().unwrap();
}

#[derive(Debug)]
struct Inner;

impl fmt::Display for Inner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "inner reason")
    }
}

impl Error for Inner {}

#[derive(Debug)]
struct Middle(Inner);

impl fmt::Display for Middle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "middle\r\nreason")
    }
}

impl Error for Middle {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.0)
    }
}

#[derive(Debug)]
struct Outer(Middle);

impl fmt::Display for Outer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "outer\nreason")
    }
}

impl Error for Outer {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.0)
    }
}

#[test]
fn exit_reason_joins_the_source_chain_with_colons() {
    let reason = format_exit_reason(&Outer(Middle(Inner)));

    let flattened: Vec<&str> = reason.split(": ").collect();
    assert_eq!(flattened.len(), 3);
    assert!(flattened[0].starts_with("outer") && flattened[0].ends_with("reason"));
    assert!(flattened[1].starts_with("middle") && flattened[1].ends_with("reason"));
    assert_eq!(flattened[2], "inner reason");
}

#[test]
fn exit_reason_has_no_line_break() {
    let reason = format_exit_reason(&Outer(Middle(Inner)));

    assert!(!reason.contains('\n') && !reason.contains('\r'));
}

#[test]
fn exit_reason_turns_a_line_break_into_a_space() {
    let reason = format_exit_reason(&LineBreak);

    assert_eq!(reason, "first second");
}

#[derive(Debug)]
struct LineBreak;

impl fmt::Display for LineBreak {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "first\nsecond")
    }
}

impl Error for LineBreak {}

#[test]
fn exit_reason_of_a_plain_error_is_its_message() {
    assert_eq!(format_exit_reason(&Inner), "inner reason");
}

#[test]
fn exit_reason_of_running_as_admin_is_the_one_line_message() {
    let reason = format_exit_reason(&CoreError::RunsAsAdmin);

    assert_eq!(
        reason,
        "TinyPane does not run with administrator rights; start it without \"Run as administrator\""
    );
}

#[test]
fn exit_reason_of_a_held_lock_is_the_one_line_message() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    let locator = build_forbidden_locator();
    let _first = claim_data_folder(&build_options(Some(path.clone())), locator.as_ref()).unwrap();
    let error = claim_data_folder(&build_options(Some(path)), locator.as_ref())
        .err()
        .unwrap();

    let reason = format_exit_reason(&error);

    assert!(reason.contains("already running"));
    assert!(!reason.contains('\n'));
}

/// A Core started and run on a thread of its own, the one that calls `run`.
struct RunningOnAThread {
    stopper: tinypane_core::platform::MessageLoopStopper,
    engine: tinypane_core::types::engine::EngineHandle,
    tray_icon: FakeTrayIcon,
    ended: mpsc::Receiver<(Result<(), CoreError>, Vec<String>)>,
}

/// Starts the Core with `tray_icon` as its Tray icon and logs what that thread logs.
fn start_and_run_on_a_thread(temp: &TempDataFolder, tray_icon: FakeTrayIcon) -> RunningOnAThread {
    let options = build_options(Some(temp.path().join("data")));
    let platform = CorePlatform {
        tray_icon: Arc::new(tray_icon.clone()),
        ..build_fake_platform(false)
    };
    let (handles_sender, handles_receiver) = mpsc::channel();
    let (ended_sender, ended) = mpsc::channel();
    thread::spawn(move || {
        let outcome = capture_logs(|| {
            let claimed =
                claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
            let running = start_core(claimed, &options, &platform).unwrap();
            let _ = handles_sender.send((running.stopper(), running.engine().clone()));
            running.run()
        });
        let _ = ended_sender.send(outcome);
    });
    let (stopper, engine) = handles_receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the Core did not start in time");
    RunningOnAThread {
        stopper,
        engine,
        tray_icon,
        ended,
    }
}

#[test]
fn run_adds_the_tray_icon_and_removes_it_when_it_returns() {
    let temp = TempDataFolder::create();
    let core = start_and_run_on_a_thread(&temp, FakeTrayIcon::default());

    core.tray_icon.wait_until_added();
    assert!(core.tray_icon.is_added());
    core.stopper.stop();

    let (result, _) = core
        .ended
        .recv_timeout(WAIT_LIMIT)
        .expect("run did not return in time");
    assert!(result.is_ok());
    assert!(!core.tray_icon.is_added());
}

#[test]
fn a_tray_icon_that_cannot_be_added_is_logged_and_the_core_keeps_running() {
    let temp = TempDataFolder::create();
    let tray_icon = FakeTrayIcon::default();
    tray_icon.set_add_failing(true);
    let core = start_and_run_on_a_thread(&temp, tray_icon);

    let settings = build_runtime().block_on(core.engine.get_settings());
    core.stopper.stop();

    assert_eq!(settings, Ok(Settings::default()));
    let (result, lines) = core
        .ended
        .recv_timeout(WAIT_LIMIT)
        .expect("run did not return in time");
    assert!(result.is_ok());
    assert!(!core.tray_icon.is_added());
    let warnings: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("WARN ") && line.contains("tray icon"))
        .collect();
    assert_eq!(warnings.len(), 1, "{lines:#?}");
}

#[test]
fn shut_down_without_run_works_and_the_icon_was_never_added() {
    let temp = TempDataFolder::create();
    let tray_icon = FakeTrayIcon::default();
    let platform = CorePlatform {
        tray_icon: Arc::new(tray_icon.clone()),
        ..build_fake_platform(false)
    };
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
    let running = start_core(claimed, &options, &platform).unwrap();

    let result = running.shut_down();

    assert!(result.is_ok());
    assert!(!tray_icon.is_added());
}

/// Starts a Core on the Simulated screen whose Power events the test sends.
fn start_with_power_events(
    temp: &TempDataFolder,
    power_events: &FakePowerEvents,
) -> tinypane_core::engine::core_start::RunningCore {
    let platform = CorePlatform {
        power_events: Box::new(power_events.clone()),
        ..build_fake_platform(false)
    };
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
    start_core(claimed, &options, &platform).unwrap()
}

#[test]
fn a_started_core_is_subscribed_to_power_events_and_shut_down_ends_the_subscription() {
    let temp = TempDataFolder::create();
    let power_events = FakePowerEvents::default();
    let running = start_with_power_events(&temp, &power_events);
    assert!(running.screen().wait_until_idle(WAIT_LIMIT));
    assert!(power_events.is_subscribed());

    running.shut_down().unwrap();

    assert!(!power_events.is_subscribed());
}

#[test]
fn dropping_a_running_core_ends_the_subscription() {
    let temp = TempDataFolder::create();
    let power_events = FakePowerEvents::default();
    let running = start_with_power_events(&temp, &power_events);
    assert!(power_events.is_subscribed());

    drop(running);

    assert!(!power_events.is_subscribed());
}

#[test]
fn a_core_whose_subscription_failed_still_starts_and_shuts_down() {
    let temp = TempDataFolder::create();
    let power_events = FakePowerEvents::new_failing();

    let running = start_with_power_events(&temp, &power_events);

    assert!(running.screen().wait_until_idle(WAIT_LIMIT));
    assert!(!power_events.is_subscribed());
    assert!(running.shut_down().is_ok());
}

/// The line the screen thread's start logs, from a Core started with `settings_json`.
fn read_start_line_with_settings(settings_json: Option<&str>) -> String {
    let (harness, lines) = capture_logs(|| match settings_json {
        Some(json) => CoreHarness::start_with_settings(json),
        None => CoreHarness::start_with_simulated_screen(),
    });
    drop(harness);
    lines
        .into_iter()
        .find(|line| line.contains("the screen thread starts"))
        .expect("the screen thread's start was not logged")
}

#[test]
fn the_interval_from_the_settings_is_logged_in_minutes_when_the_screen_thread_starts() {
    assert!(read_start_line_with_settings(Some(r#"{"recoveryRedrawMinutes": 90}"#)).contains("90"));
    assert!(read_start_line_with_settings(None).contains("60"));
}

#[test]
fn an_interval_of_zero_is_logged_as_off() {
    let line = read_start_line_with_settings(Some(r#"{"recoveryRedrawMinutes": 0}"#));

    assert!(line.contains("off"), "{line}");
}

#[test]
fn an_interval_in_minutes_is_not_logged_as_off() {
    let line = read_start_line_with_settings(Some(r#"{"recoveryRedrawMinutes": 90}"#));

    assert!(!line.contains("off"), "{line}");
}

// Quit

/// Fails the test unless the Screen is Dark the way the Core makes it and its port is closed.
fn assert_is_dark(screen: &SimulatedScreen) {
    match DARK_SCREEN_METHOD {
        DarkScreenMethod::BacklightOff => assert!(!screen.is_backlight_on(), "the backlight is on"),
        DarkScreenMethod::BlackFill => assert!(
            screen.picture().bytes().iter().all(|byte| *byte == 0),
            "a pixel is not black"
        ),
    }
    assert!(!screen.is_port_open(), "the port is open");
}

#[test]
fn start_core_gives_a_quit_three_seconds_and_a_longer_limit_can_be_given() {
    let temp = TempDataFolder::create();
    let running = start_simulated_core(&temp);
    assert_eq!(running.quit_requester().time_left(), QUIT_DEADLINE);
    running.shut_down().unwrap();

    let options = build_options(Some(temp.path().join("data")));
    let platform = build_fake_platform(false);
    let claimed = claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
    let running =
        start_core_with_quit_deadline(claimed, &options, &platform, Duration::from_secs(7))
            .unwrap();

    assert_eq!(running.quit_requester().time_left(), Duration::from_secs(7));
    running.shut_down().unwrap();
}

#[test]
fn shut_down_alone_leaves_the_screen_dark_with_the_port_closed_and_ends_no_process() {
    let temp = TempDataFolder::create();
    let process_exit = FakeProcessExit::default();
    let platform = CorePlatform {
        process_exit: Arc::new(process_exit.clone()),
        ..build_fake_platform(false)
    };
    let options = build_options(Some(temp.path().join("data")));
    let claimed = claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
    let running = start_core(claimed, &options, &platform).unwrap();
    assert!(running.screen().wait_until_idle(WAIT_LIMIT));
    let screen = running.simulated_screen().unwrap().clone();

    running.shut_down().unwrap();

    assert_is_dark(&screen);
    assert!(process_exit.exits().is_empty());
}

/// What a test needs of a Core that runs on a thread of its own.
struct CoreOnAThread {
    stopper: MessageLoopStopper,
    quit_requester: QuitRequester,
    screen: ScreenHandle,
    simulated_screen: SimulatedScreen,
    tray_icon: FakeTrayIcon,
    process_exit: FakeProcessExit,
    ended: mpsc::Receiver<Result<(), CoreError>>,
}

/// Starts the Core and calls `run` on a thread of its own; returns when the Screen is idle.
fn run_on_a_thread(data_folder_path: &Path) -> CoreOnAThread {
    let tray_icon = FakeTrayIcon::default();
    let process_exit = FakeProcessExit::default();
    let platform = CorePlatform {
        tray_icon: Arc::new(tray_icon.clone()),
        process_exit: Arc::new(process_exit.clone()),
        ..build_fake_platform(false)
    };
    let options = build_options(Some(data_folder_path.to_path_buf()));
    let (handles_sender, handles_receiver) = mpsc::channel();
    let (ended_sender, ended) = mpsc::channel();
    thread::spawn(move || {
        let claimed = claim_data_folder(&options, platform.data_folder_locator.as_ref()).unwrap();
        let running = start_core(claimed, &options, &platform).unwrap();
        let _ = handles_sender.send((
            running.stopper(),
            running.quit_requester().clone(),
            running.screen().clone(),
            running.simulated_screen().unwrap().clone(),
        ));
        let _ = ended_sender.send(running.run());
    });
    let (stopper, quit_requester, screen, simulated_screen) = handles_receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the Core did not start in time");
    assert!(screen.wait_until_idle(WAIT_LIMIT));
    CoreOnAThread {
        stopper,
        quit_requester,
        screen,
        simulated_screen,
        tray_icon,
        process_exit,
        ended,
    }
}

/// Fails the test unless `run` ended well, the way a Quit ends: Dark, port closed, icon gone,
/// no forced exit, and the lock free at once.
fn assert_ended_like_a_quit(core: &CoreOnAThread, data_folder_path: &Path) {
    let result = core
        .ended
        .recv_timeout(WAIT_LIMIT)
        .expect("run did not return in time");
    assert!(result.is_ok(), "{result:?}");
    assert_is_dark(&core.simulated_screen);
    assert!(!core.tray_icon.is_added());
    assert!(core.process_exit.exits().is_empty());
    let locator = build_forbidden_locator();
    let claimed = claim_data_folder(
        &build_options(Some(data_folder_path.to_path_buf())),
        locator.as_ref(),
    );
    assert!(claimed.is_ok());
}

#[test]
fn a_run_ended_by_the_stopper_quits_like_a_menu_quit() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    let core = run_on_a_thread(&path);
    core.tray_icon.wait_until_added();

    core.stopper.stop();

    assert_ended_like_a_quit(&core, &path);
    assert!(core.screen.wait_until_idle(WAIT_LIMIT));
}

#[test]
fn ending_the_message_loop_from_another_thread_ends_a_run_the_same_way() {
    let temp = TempDataFolder::create();
    let path = temp.path().join("data");
    let core = run_on_a_thread(&path);
    core.tray_icon.wait_until_added();
    let requester = core.quit_requester.clone();

    thread::spawn(move || requester.end_message_loop())
        .join()
        .unwrap();

    assert_ended_like_a_quit(&core, &path);
    assert!(core.tray_icon.closed_menu_count() >= 1);
}

const ONE_HOUR: Duration = Duration::from_secs(3600);

/// A QuitRequester on fakes, for running the Engine thread's body on the test thread.
struct EngineThreadParts {
    requester: QuitRequester,
    message_loop: MessageLoop,
    tray_icon: FakeTrayIcon,
    process_exit: FakeProcessExit,
}

fn build_engine_thread_parts(deadline: Duration) -> EngineThreadParts {
    let message_loop = MessageLoop::new().unwrap();
    let tray_icon = FakeTrayIcon::default();
    let process_exit = FakeProcessExit::default();
    let requester = QuitRequester::new(
        message_loop.stopper(),
        Arc::new(tray_icon.clone()),
        Arc::new(process_exit.clone()),
        deadline,
    );
    EngineThreadParts {
        requester,
        message_loop,
        tray_icon,
        process_exit,
    }
}

fn engine_end_warnings(lines: &[String]) -> usize {
    lines
        .iter()
        .filter(|line| {
            line.starts_with("WARN") && line.contains("the engine thread ended by itself")
        })
        .count()
}

#[test]
fn an_engine_thread_that_ends_by_itself_starts_the_quit_limit_so_the_process_is_ended_in_time() {
    let parts = build_engine_thread_parts(Duration::from_millis(300));
    // Kept alive: a dropped sender would be a planned stop.
    let (_stop_engine, engine_stopped) = oneshot::channel::<()>();
    let t0 = Instant::now();

    let ((), lines) = capture_logs(|| {
        run_engine_thread(
            build_runtime(),
            async {},
            engine_stopped,
            parts.requester.clone(),
        );
    });
    // Nothing runs the loop or finishes the Quit, as when the menu holds the main thread.
    let exit = parts.process_exit.wait_for_exit();

    assert!(exit >= t0 + Duration::from_millis(300));
    assert_eq!(parts.process_exit.exits().len(), 1);
    assert_eq!(engine_end_warnings(&lines), 1, "{lines:?}");
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 1);
    assert_eq!(parts.requester.time_left(), Duration::ZERO);
    parts.requester.finish();
}

#[test]
fn an_engine_thread_that_panics_starts_the_quit_limit_too() {
    let parts = build_engine_thread_parts(Duration::from_millis(300));
    let (_stop_engine, engine_stopped) = oneshot::channel::<()>();

    let (result, _lines) = capture_logs(|| {
        catch_unwind(AssertUnwindSafe(|| {
            run_engine_thread(
                build_runtime(),
                async { panic!("engine") },
                engine_stopped,
                parts.requester.clone(),
            );
        }))
    });
    assert!(result.is_err());
    parts.process_exit.wait_for_exit();

    assert_eq!(parts.process_exit.exits().len(), 1);
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 1);
    parts.requester.finish();
}

#[test]
fn an_engine_thread_that_is_told_to_stop_starts_no_quit_limit_and_logs_nothing() {
    let parts = build_engine_thread_parts(ONE_HOUR);
    let (stop_engine, engine_stopped) = oneshot::channel::<()>();
    stop_engine.send(()).unwrap();

    let ((), lines) = capture_logs(|| {
        run_engine_thread(
            build_runtime(),
            future::pending::<()>(),
            engine_stopped,
            parts.requester.clone(),
        );
    });

    assert!(lines.is_empty(), "{lines:?}");
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 1);
    assert!(parts.requester.start_deadline());
    parts.requester.finish();
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn a_stop_that_arrives_with_the_end_of_the_work_is_a_planned_end() {
    // Both are ready at once; without the stop checked first, a tie is picked at random.
    for _ in 0..20 {
        let parts = build_engine_thread_parts(ONE_HOUR);
        let (stop_engine, engine_stopped) = oneshot::channel::<()>();
        stop_engine.send(()).unwrap();

        let ((), lines) = capture_logs(|| {
            run_engine_thread(
                build_runtime(),
                async {},
                engine_stopped,
                parts.requester.clone(),
            );
        });

        assert!(lines.is_empty(), "{lines:?}");
        assert!(parts.message_loop.run().is_ok());
        assert!(parts.requester.start_deadline());
        parts.requester.finish();
        assert!(parts.process_exit.exits().is_empty());
    }
}

#[test]
fn an_engine_thread_whose_stop_sender_is_dropped_starts_no_quit_limit() {
    let parts = build_engine_thread_parts(ONE_HOUR);
    let (stop_engine, engine_stopped) = oneshot::channel::<()>();
    drop(stop_engine);

    let ((), lines) = capture_logs(|| {
        run_engine_thread(
            build_runtime(),
            future::pending::<()>(),
            engine_stopped,
            parts.requester.clone(),
        );
    });

    assert!(lines.is_empty(), "{lines:?}");
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 1);
    assert!(parts.requester.start_deadline());
    parts.requester.finish();
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn an_engine_thread_that_ends_by_itself_after_a_quit_request_logs_no_warning_and_starts_nothing_new()
 {
    let parts = build_engine_thread_parts(ONE_HOUR);
    let (_stop_engine, engine_stopped) = oneshot::channel::<()>();

    let ((), lines) = capture_logs(|| {
        parts.requester.request(QuitReason::TrayIcon);
        run_engine_thread(
            build_runtime(),
            async {},
            engine_stopped,
            parts.requester.clone(),
        );
    });

    assert_eq!(engine_end_warnings(&lines), 0, "{lines:?}");
    assert_eq!(parts.tray_icon.closed_menu_count(), 2);
    parts.requester.finish();
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn an_unplanned_engine_end_that_the_core_finishes_in_time_ends_no_process() {
    let parts = build_engine_thread_parts(ONE_HOUR);
    let (_stop_engine, engine_stopped) = oneshot::channel::<()>();

    let (_, _lines) = capture_logs(|| {
        run_engine_thread(
            build_runtime(),
            async {},
            engine_stopped,
            parts.requester.clone(),
        );
    });

    assert!(!parts.requester.start_deadline());
    assert!(parts.requester.time_left() <= ONE_HOUR);
    parts.requester.finish();
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn a_planned_shut_down_starts_no_quit_limit() {
    let temp = TempDataFolder::create();
    let running = start_simulated_core(&temp);
    let quit_requester = running.quit_requester().clone();

    running.shut_down().unwrap();

    assert!(quit_requester.start_deadline());
    quit_requester.finish();
}
