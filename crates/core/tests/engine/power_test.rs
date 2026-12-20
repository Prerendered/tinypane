// Covers the way of a Power event to the screen thread, and what the Core holds up for it.

use std::fs;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::data_folder::BROKEN_FILE_SUFFIX;
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::power::SLEEP_WAIT_LIMIT;
use tinypane_core::constants::screen::DARK_SCREEN_METHOD;
use tinypane_core::constants::settings::SETTINGS_FILE_NAME;
use tinypane_core::engine::power::{handle_power_event, subscribe_power_events};
use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_thread::{ScreenThread, spawn_screen_thread};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::power::PowerEvent;
use tinypane_core::types::screen::{Brightness, DarkScreenMethod, ScreenStatus};
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::core_harness::CoreHarness;
use crate::tools::fake_power_events::FakePowerEvents;
use crate::tools::faulty_connector::FaultyConnector;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::log_capture::capture_logs;
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// For a pass over the throttled link.
const SLOW_IDLE_LIMIT: Duration = Duration::from_secs(60);
/// How often a call that did not come in the middle of the transfer, or in time, is tried again.
const ATTEMPTS: usize = 5;
/// FILE_SHARE_DELETE only: nobody else may read the file, but it could still be replaced.
const SHARE_DELETE_ONLY: u32 = 4;

fn solid_frame(value: u16) -> Frame {
    let mut frame = Frame::new(Orientation::Portrait);
    let (width, height) = (frame.width(), frame.height());
    fill_frame_area(
        &mut frame,
        0,
        0,
        width,
        height,
        Rgb565::from_bytes(value.to_le_bytes()),
    );
    frame
}

fn start_on(connector: impl ScreenConnector + 'static) -> ScreenThread {
    spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, None, |_| {}).unwrap()
}

/// Polls an observable condition; the poll is not a way to order events, only to see one.
fn wait_until(limit: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !condition() {
        assert!(Instant::now() < deadline, "the condition never held");
        thread::yield_now();
    }
}

fn count_level(lines: &[String], level: &str) -> usize {
    lines.iter().filter(|line| line.starts_with(level)).count()
}

fn is_dark(screen: &SimulatedScreen) -> bool {
    let is_picture_dark = match DARK_SCREEN_METHOD {
        DarkScreenMethod::BacklightOff => !screen.is_backlight_on(),
        DarkScreenMethod::BlackFill => screen.picture().bytes().iter().all(|byte| *byte == 0),
    };
    is_picture_dark && !screen.is_port_open()
}

/// A thread whose Screen shows `frame`.
fn start_showing(screen: &SimulatedScreen, frame: &Frame) -> ScreenThread {
    let thread = start_on(screen.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.handle().publish_frame(frame.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(frame));
    assert!(screen.is_backlight_on());
    thread
}

#[test]
fn a_suspend_while_a_write_hangs_returns_after_the_wait_limit_and_before_the_write_is_released() {
    let (connector, hang) = FaultyConnector::hanging(5);
    let thread = start_on(connector);
    let handle = thread.handle().clone();
    handle.publish_frame(solid_frame(0x1000));
    hang.wait_until_reached(IDLE_LIMIT);
    let (sender, receiver) = mpsc::channel();
    let caller = {
        let handle = handle.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let ((), lines) = capture_logs(|| handle_power_event(&handle, PowerEvent::Suspending));
            let _ = sender.send((started.elapsed(), lines));
        })
    };

    let (elapsed, lines) = receiver
        .recv_timeout(IDLE_LIMIT)
        .expect("the handler did not return");
    caller.join().unwrap();

    assert!(elapsed >= SLEEP_WAIT_LIMIT, "{elapsed:?}");
    assert!(!hang.is_transport_dropped());
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    assert_eq!(count_level(&lines, "INFO"), 0, "{lines:?}");
    hang.release();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(hang.is_transport_dropped());
    thread.stop();
}

#[test]
fn a_suspend_returns_only_when_the_screen_is_dark() {
    for _ in 0..ATTEMPTS {
        let screen = SimulatedScreen::new();
        let thread = start_on(screen.clone());
        let handle = thread.handle().clone();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        screen.set_link_throttled(true);
        handle.publish_frame(solid_frame(0x2222));
        wait_until(SLOW_IDLE_LIMIT, || screen.pixel_bytes_received() > 0);
        let bytes_before = screen.pixel_bytes_received();

        let ((), lines) = capture_logs(|| handle_power_event(&handle, PowerEvent::Suspending));

        // Dark at the moment of return, with no wait in between.
        let is_dark_at_return = is_dark(&screen);
        let is_in_time = count_level(&lines, "INFO") == 1 && count_level(&lines, "WARN") == 0;
        screen.set_link_throttled(false);
        thread.stop();
        // A busy machine may have outlasted the wait, and a stalled test thread may have let the
        // redraw end: neither proves anything, so the call is tried again.
        if is_in_time && bytes_before < FULL_FRAME_BYTES {
            assert!(
                is_dark_at_return,
                "the handler returned before the Screen was dark"
            );
            return;
        }
    }
    panic!("no call came in the middle of a redraw and in time in {ATTEMPTS} attempts");
}

#[test]
fn a_suspend_with_no_screen_connected_logs_one_info_and_no_warning() {
    let screen = SimulatedScreen::new();
    screen.unplug();
    let thread = start_on(screen.clone());
    let handle = thread.handle().clone();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(handle.screen_status(), ScreenStatus::Searching);

    let ((), lines) = capture_logs(|| handle_power_event(&handle, PowerEvent::Suspending));

    assert_eq!(count_level(&lines, "INFO"), 1, "{lines:?}");
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
    thread.stop();
}

#[test]
fn a_resume_log_line_says_the_light_was_requested_and_not_that_the_screen_is_lit() {
    let screen = SimulatedScreen::new();
    let frame = solid_frame(0x3333);
    let thread = start_showing(&screen, &frame);
    let handle = thread.handle().clone();
    handle_power_event(&handle, PowerEvent::Suspending);
    assert!(handle.wait_until_idle(IDLE_LIMIT));

    let ((), lines) = capture_logs(|| handle_power_event(&handle, PowerEvent::Resumed));

    let info: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("INFO"))
        .collect();
    assert_eq!(info.len(), 1, "{lines:?}");
    assert!(info[0].contains("requested"), "{lines:?}");
    assert!(!info[0].contains("lit again"), "{lines:?}");
    thread.stop();
}

#[test]
fn a_resume_logs_one_info_asks_for_the_light_and_the_screen_is_drawn_when_it_is_there() {
    let screen = SimulatedScreen::new();
    let frame = solid_frame(0x3333);
    let thread = start_showing(&screen, &frame);
    let handle = thread.handle().clone();
    handle_power_event(&handle, PowerEvent::Suspending);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(is_dark(&screen));
    screen.reset_counters();

    let ((), lines) = capture_logs(|| handle_power_event(&handle, PowerEvent::Resumed));

    assert_eq!(count_level(&lines, "INFO"), 1, "{lines:?}");
    assert_eq!(count_level(&lines, "WARN"), 0, "{lines:?}");
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&frame));
    assert!(screen.is_backlight_on());
    assert!(screen.is_port_open());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(screen.protocol_violations(), 0);
    thread.stop();
}

#[test]
fn a_subscription_that_fails_gives_none_one_warning_and_a_screen_that_still_draws() {
    let screen = SimulatedScreen::new();
    let thread = start_on(screen.clone());
    let handle = thread.handle().clone();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    let power_events = FakePowerEvents::new_failing();

    let (subscription, lines) = capture_logs(|| subscribe_power_events(&power_events, &handle));

    assert!(subscription.is_none());
    assert_eq!(count_level(&lines, "WARN"), 1, "{lines:?}");
    let frame = solid_frame(0x4444);
    handle.publish_frame(frame.clone());
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&frame));
    assert!(!power_events.is_subscribed());
    thread.stop();
}

#[test]
fn a_subscription_passes_sleep_and_wake_up_to_the_screen_and_dropping_it_ends_that() {
    let screen = SimulatedScreen::new();
    let frame = solid_frame(0x5555);
    let thread = start_showing(&screen, &frame);
    let handle = thread.handle().clone();
    let power_events = FakePowerEvents::default();

    let subscription = subscribe_power_events(&power_events, &handle);

    assert!(subscription.is_some());
    assert!(power_events.is_subscribed());
    power_events.send(PowerEvent::Suspending);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(is_dark(&screen));
    power_events.send(PowerEvent::Resumed);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&frame));
    assert!(screen.is_backlight_on());
    assert!(screen.is_port_open());
    drop(subscription);
    assert!(!power_events.is_subscribed());
    power_events.send(PowerEvent::Suspending);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(
        screen.is_backlight_on(),
        "a dropped subscription still darkened the Screen"
    );
    assert!(screen.is_port_open());
    thread.stop();
}

#[test]
fn a_settings_file_that_cannot_be_read_is_never_replaced_by_a_sleep_a_wake_up_or_a_shut_down() {
    let temp = TempDataFolder::create();
    let data_path = temp.path().join("data");
    fs::create_dir_all(&data_path).unwrap();
    let settings_path = data_path.join(SETTINGS_FILE_NAME);
    let bytes = br#"{ "recoveryRedrawMinutes": 90 }"#;
    fs::write(&settings_path, bytes).unwrap();
    let holder = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_DELETE_ONLY)
        .open(&settings_path)
        .unwrap();
    let options = StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(data_path.clone()),
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    };
    let harness = CoreHarness::start(&options).unwrap();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    harness.power_events().send(PowerEvent::Suspending);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness.power_events().send(PowerEvent::Resumed);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness.shut_down().unwrap();

    drop(holder);
    assert_eq!(fs::read(&settings_path).unwrap(), bytes);
    assert!(
        !data_path
            .join(format!("{SETTINGS_FILE_NAME}{BROKEN_FILE_SUFFIX}"))
            .exists()
    );
}
