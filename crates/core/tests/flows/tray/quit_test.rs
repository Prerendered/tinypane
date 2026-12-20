// Replays a Quit from the Tray icon, from Windows and from an installer.

use std::fs;
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tinypane_core::constants::data_folder::INSTANCE_LOCK_FILE_NAME;
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::quit::{QUIT_DEADLINE, QUIT_RESERVE};
use tinypane_core::constants::screen::{DARK_SCREEN_METHOD, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::constants::settings::SETTINGS_FILE_NAME;
use tinypane_core::engine::core_start::CoreError;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::engine::EngineMessage;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::power::PowerEvent;
use tinypane_core::types::quit::QuitReason;
use tinypane_core::types::screen::{DarkScreenMethod, ScreenStatus};
use tinypane_core::types::tray::TrayAction;

use crate::tools::core_harness::wait_for_handle_status;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::running_core_harness::RunningCoreHarness;
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated, so nothing here asserts that something was
/// fast; a Core that was not told to Quit has no limit that could end it before the test does.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
const ONE_HOUR: Duration = Duration::from_secs(3600);

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// A Frame that differs from every picture the Screen shows before it.
fn solid_frame(value: u16) -> Frame {
    let mut frame = Frame::new(Orientation::Portrait);
    fill_frame_area(
        &mut frame,
        0,
        0,
        SCREEN_WIDTH,
        SCREEN_HEIGHT,
        Rgb565::from_bytes(value.to_le_bytes()),
    );
    frame
}

/// Polls an observable condition; the poll is not a way to order events, only to see one.
fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + IDLE_LIMIT;
    while !condition() {
        assert!(Instant::now() < deadline, "the condition never held");
        thread::sleep(Duration::from_millis(1));
    }
}

fn is_dark(screen: &SimulatedScreen) -> bool {
    let is_picture_dark = match DARK_SCREEN_METHOD {
        DarkScreenMethod::BacklightOff => !screen.is_backlight_on(),
        DarkScreenMethod::BlackFill => screen.picture().bytes().iter().all(|byte| *byte == 0),
    };
    is_picture_dark && !screen.is_port_open()
}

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

/// The Core's newest Frame is being drawn and its write is blocked: the Screen sees nothing more
/// until the hang ends.
fn start_mid_redraw(harness: &RunningCoreHarness) {
    let screen = harness.simulated_screen();
    screen.set_write_hang(true);
    harness.screen().publish_frame(solid_frame(0x2222));
    wait_until(|| screen.is_write_blocked());
}

/// A click on the menu's Quit, on a thread of its own: the call returns when the Quit is done.
fn choose_quit_on_a_thread(tray_icon: &FakeTrayIcon) -> JoinHandle<()> {
    let tray_icon = tray_icon.clone();
    thread::spawn(move || tray_icon.choose(TrayAction::Quit))
}

/// Fails the test unless nothing ended the process by force.
fn assert_no_exit(harness: &RunningCoreHarness) {
    assert!(harness.process_exit().exits().is_empty());
}

#[test]
fn quit_from_the_menu_leaves_the_screen_dark_the_port_closed_and_the_icon_gone() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    assert!(screen.is_port_open());

    harness.tray_icon().choose(TrayAction::Quit);

    assert_is_dark(&screen);
    assert_eq!(screen.protocol_violations(), 0);
    assert!(harness.wait_for_end().is_ok());
    assert!(!harness.tray_icon().is_added());
    assert!(harness.tray_icon().closed_menu_count() >= 1);
    assert_no_exit(&harness);
}

#[test]
fn quit_in_the_middle_of_a_full_redraw_finishes_the_command_in_flight_and_goes_dark() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    start_mid_redraw(&harness);

    let quitter = choose_quit_on_a_thread(harness.tray_icon());
    // The request closes the menu first: the Quit has begun when the count is 1.
    wait_until(|| harness.tray_icon().closed_menu_count() >= 1);
    screen.set_write_hang(false);
    quitter.join().unwrap();

    assert_is_dark(&screen);
    assert_eq!(screen.protocol_violations(), 0);
    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
}

#[test]
fn sign_out_shutdown_and_an_installer_run_the_whole_quit_inside_the_call() {
    for reason in [QuitReason::SessionEnd, QuitReason::Installer] {
        let mut harness = RunningCoreHarness::start();
        let screen = harness.simulated_screen().clone();

        harness.tray_icon().request_quit(reason);

        assert_is_dark(&screen);
        assert_eq!(screen.protocol_violations(), 0, "{reason:?}");
        assert!(harness.wait_for_end().is_ok(), "{reason:?}");
        assert!(!harness.tray_icon().is_added(), "{reason:?}");
        assert_no_exit(&harness);
    }
}

#[test]
fn a_write_that_never_returns_ends_the_process_after_the_screens_share_and_the_icon_is_gone() {
    let folder = TempDataFolder::create();
    let mut harness = RunningCoreHarness::start_in(&folder.path().join("data"), QUIT_DEADLINE);
    start_mid_redraw(&harness);
    let t0 = Instant::now();

    let quitter = choose_quit_on_a_thread(harness.tray_icon());
    let exit = harness.process_exit().wait_for_exit();

    assert!(exit >= t0 + QUIT_DEADLINE - QUIT_RESERVE);
    assert!(harness.simulated_screen().is_write_blocked());
    let result = harness.wait_for_end();
    assert!(
        matches!(result, Err(CoreError::ScreenStopTimedOut)),
        "{result:?}"
    );
    assert!(!harness.tray_icon().is_added());
    assert_eq!(harness.process_exit().exits().len(), 1);
    quitter.join().unwrap();
}

#[test]
fn an_engine_that_never_ends_does_not_keep_the_screen_lit_and_the_deadline_ends_the_process() {
    let folder = TempDataFolder::create();
    let mut harness = RunningCoreHarness::start_in(&folder.path().join("data"), QUIT_DEADLINE);
    let screen = harness.simulated_screen().clone();
    harness.tray_icon().hold_shows();
    screen.unplug();
    harness.tray_icon().wait_until_show_is_held();
    screen.replug("SIM2");
    wait_until(|| screen.is_port_open());
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    let t0 = Instant::now();

    let quitter = choose_quit_on_a_thread(harness.tray_icon());
    wait_until(|| is_dark(&screen));
    let exit = harness.process_exit().wait_for_exit();

    assert!(exit >= t0 + QUIT_DEADLINE);
    assert_eq!(harness.process_exit().exits().len(), 1);
    harness.tray_icon().release_shows();
    assert!(harness.wait_for_end().is_ok());
    quitter.join().unwrap();
    assert_is_dark(&screen);
}

#[test]
fn a_power_subscription_that_is_slow_to_end_does_not_keep_the_screen_lit() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    harness.power_events().hold_unsubscribing();

    let quitter = choose_quit_on_a_thread(harness.tray_icon());
    wait_until(|| is_dark(&screen));

    assert!(harness.power_events().is_subscribed());
    harness.power_events().release_unsubscribing();
    quitter.join().unwrap();
    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
    assert!(!harness.power_events().is_subscribed());
}

#[test]
fn a_quit_while_a_suspend_call_runs_ends_cleanly_once_the_blocked_write_is_over() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    start_mid_redraw(&harness);
    let suspender = {
        let power_events = harness.power_events().clone();
        thread::spawn(move || power_events.send(PowerEvent::Suspending))
    };
    wait_until(|| harness.power_events().is_handler_running() || suspender.is_finished());

    let quitter = choose_quit_on_a_thread(harness.tray_icon());
    wait_until(|| harness.tray_icon().closed_menu_count() >= 1);
    screen.unplug();
    suspender.join().unwrap();
    quitter.join().unwrap();

    assert!(harness.wait_for_end().is_ok());
    assert!(!screen.is_port_open());
    assert_no_exit(&harness);
}

#[test]
fn a_quit_while_searching_ends_cleanly_and_leaves_the_screen_to_other_programs() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    screen.unplug();
    wait_for_handle_status(harness.screen(), &ScreenStatus::Searching, IDLE_LIMIT);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    harness.tray_icon().choose(TrayAction::Quit);

    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
    screen.replug("SIM2");
    assert!(screen.connect().is_ok());
}

#[test]
fn a_quit_while_the_port_is_busy_ends_cleanly_and_leaves_the_port_to_its_owner() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    screen.set_port_busy(true);
    screen.replug("COM11");
    let busy = ScreenStatus::PortBusy {
        port_name: "COM11".to_string(),
    };
    wait_for_handle_status(harness.screen(), &busy, IDLE_LIMIT);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    harness.tray_icon().choose(TrayAction::Quit);

    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
    screen.set_port_busy(false);
    assert!(screen.connect().is_ok());
}

#[test]
fn a_quit_while_the_pc_sleeps_sends_nothing_and_a_later_resume_changes_nothing() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    harness.power_events().send(PowerEvent::Suspending);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    screen.reset_counters();

    harness.tray_icon().choose(TrayAction::Quit);

    assert_is_dark(&screen);
    assert_eq!(screen.pixel_bytes_received(), 0);
    assert!(harness.wait_for_end().is_ok());
    harness.power_events().send(PowerEvent::Resumed);
    assert_is_dark(&screen);
    assert_eq!(screen.pixel_bytes_received(), 0);
    assert_eq!(screen.protocol_violations(), 0);
    assert_no_exit(&harness);
}

#[test]
fn a_quit_right_after_a_resume_ends_dark_with_the_port_closed() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    harness.power_events().send(PowerEvent::Suspending);
    harness.power_events().send(PowerEvent::Resumed);

    harness.tray_icon().choose(TrayAction::Quit);

    assert_is_dark(&screen);
    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
}

#[test]
fn a_second_quit_after_the_first_changes_nothing() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    harness.tray_icon().choose(TrayAction::Quit);
    assert!(harness.wait_for_end().is_ok());
    screen.reset_counters();

    harness
        .tray_icon()
        .request_quit_after_removal(QuitReason::SessionEnd);

    assert_is_dark(&screen);
    assert_eq!(screen.pixel_bytes_received(), 0);
    assert_eq!(screen.protocol_violations(), 0);
    assert_no_exit(&harness);
}

#[test]
fn two_quits_in_the_middle_of_a_full_redraw_both_return_with_the_port_closed() {
    let mut harness = RunningCoreHarness::start();
    let screen = harness.simulated_screen().clone();
    start_mid_redraw(&harness);

    let from_the_menu = {
        let tray_icon = harness.tray_icon().clone();
        let screen = screen.clone();
        thread::spawn(move || {
            tray_icon.choose(TrayAction::Quit);
            assert!(!screen.is_port_open(), "the menu's Quit returned too early");
        })
    };
    // The first Quit ends the message loop and the loop's end takes the icon away: a second one
    // that starts after it reaches the icon as a late message, never as one to an icon that is there.
    wait_until(|| harness.tray_icon().closed_menu_count() >= 1);
    let from_windows = {
        let tray_icon = harness.tray_icon().clone();
        let screen = screen.clone();
        thread::spawn(move || {
            tray_icon.request_quit_after_removal(QuitReason::SessionEnd);
            assert!(!screen.is_port_open(), "Windows' Quit returned too early");
        })
    };
    wait_until(|| harness.tray_icon().closed_menu_count() >= 2);
    screen.set_write_hang(false);
    from_the_menu.join().unwrap();
    from_windows.join().unwrap();

    assert_is_dark(&screen);
    assert!(harness.wait_for_end().is_ok());
    assert_no_exit(&harness);
}

#[test]
fn an_engine_message_cannot_quit_the_core() {
    let harness = RunningCoreHarness::start();
    let runtime = build_runtime();

    runtime
        .block_on(harness.engine().send(EngineMessage::TrayActionChosen {
            action: TrayAction::Quit,
        }))
        .unwrap();
    let settings = runtime.block_on(harness.engine().get_settings());

    assert!(settings.is_ok());
    assert!(harness.is_running());
    assert!(harness.simulated_screen().is_port_open());
    assert!(harness.tray_icon().is_added());
    assert_eq!(harness.quit_requester().time_left(), ONE_HOUR);
    assert_no_exit(&harness);
}

#[test]
fn the_next_start_lights_the_screen_again_and_sends_a_full_redraw() {
    let folder = TempDataFolder::create();
    let path = folder.path().join("data");
    let mut first = RunningCoreHarness::start_in(&path, ONE_HOUR);
    first.tray_icon().choose(TrayAction::Quit);
    assert!(first.wait_for_end().is_ok());

    let second = RunningCoreHarness::start_in(&path, ONE_HOUR);

    let screen = second.simulated_screen();
    let start_picture = build_native_frame(&build_start_frame(Orientation::Portrait));
    assert!(screen.is_backlight_on());
    assert!(screen.is_port_open());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert!(screen.picture() == start_picture);
    assert_eq!(screen.protocol_violations(), 0);
}

/// The names and bytes of every file in the folder but the lock, oldest name first; nothing for
/// a folder that does not exist.
fn read_files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<(String, Vec<u8>)> = entries
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .filter(|(name, _)| name != INSTANCE_LOCK_FILE_NAME)
        .collect();
    files.sort();
    files
}

#[test]
fn a_quit_changes_no_setting_and_creates_no_file_but_the_lock() {
    for settings_json in [Some(r#"{"recoveryRedrawMinutes": 90}"#), None] {
        let folder = TempDataFolder::create();
        let path = folder.path().join("data");
        if let Some(settings_json) = settings_json {
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join(SETTINGS_FILE_NAME), settings_json).unwrap();
        }
        let before = read_files(&path);
        let mut harness = RunningCoreHarness::start_in(&path, ONE_HOUR);

        harness.tray_icon().choose(TrayAction::Quit);
        assert!(harness.wait_for_end().is_ok());

        assert_eq!(read_files(&path), before, "{settings_json:?}");
    }
}
