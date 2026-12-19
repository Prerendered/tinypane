// Replays sleep, resume and long use.

use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::power::{RESUME_MERGE_WINDOW, RESUME_STATUS_GRACE};
use tinypane_core::constants::screen::{DARK_SCREEN_METHOD, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::frame::{Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::power::PowerEvent;
use tinypane_core::types::screen::{Brightness, DarkScreenMethod, ScreenStatus};

use crate::tools::core_harness::CoreHarness;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// For waits over the throttled link, and for the search that reports a lost Screen.
const SLOW_IDLE_LIMIT: Duration = Duration::from_secs(60);
/// How often a sleep that came too late (the whole transfer ended first) is tried again.
const STALL_ATTEMPTS: usize = 5;
/// Well inside the grace after a resume: a status that is still the old one then proves it was
/// withheld.
const INSIDE_THE_GRACE: Duration = Duration::from_secs(8);

fn start_idle_core() -> CoreHarness {
    let harness = CoreHarness::start_with_simulated_screen();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness
}

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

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

fn start_picture() -> NativeFrame {
    build_native_frame(&build_start_frame(Orientation::Portrait))
}

/// The PC is about to sleep; returns once the screen thread is idle again, as the handler may
/// have given up after its limit on a busy machine.
fn suspend(harness: &CoreHarness) {
    harness.power_events().send(PowerEvent::Suspending);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
}

fn resume(harness: &CoreHarness) {
    harness.power_events().send(PowerEvent::Resumed);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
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

/// Fails the test unless the Screen is on, prepared, shows `picture` and saw no violation.
fn assert_is_lit_with(screen: &SimulatedScreen, picture: &NativeFrame) {
    assert!(screen.picture() == *picture);
    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert!(screen.is_port_open());
    assert_eq!(screen.protocol_violations(), 0);
}

/// Polls an observable condition; the poll is not a way to order events, only to see one.
fn wait_until(limit: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !condition() {
        assert!(Instant::now() < deadline, "the condition never held");
        thread::yield_now();
    }
}

/// Lets what the screen thread posted reach the Engine, so a view that was going to be shown is.
fn let_the_engine_catch_up(harness: &CoreHarness) {
    let settings = build_runtime().block_on(harness.engine().get_settings());
    assert!(settings.is_ok());
}

#[test]
fn before_the_pc_sleeps_the_screen_goes_dark_and_its_port_is_closed() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    assert_is_lit_with(&screen, &start_picture());
    screen.reset_counters();

    suspend(&harness);

    assert_is_dark(&screen);
    assert_eq!(screen.protocol_violations(), 0);
    if DARK_SCREEN_METHOD == DarkScreenMethod::BacklightOff {
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(screen.picture() == start_picture());
    }
}

#[test]
fn a_sleep_in_the_middle_of_a_full_redraw_ends_dark_and_the_wake_up_draws_the_whole_newest_picture()
{
    for _ in 0..STALL_ATTEMPTS {
        let harness = start_idle_core();
        let screen = harness.simulated_screen().clone();
        screen.reset_counters();
        screen.set_link_throttled(true);
        let changed = solid_frame(0x1357);
        harness.screen().publish_frame(changed.clone());
        wait_until(SLOW_IDLE_LIMIT, || screen.pixel_bytes_received() > 0);
        let bytes_before_suspend = screen.pixel_bytes_received();

        harness.power_events().send(PowerEvent::Suspending);
        assert!(harness.screen().wait_until_idle(SLOW_IDLE_LIMIT));

        let bytes_when_dark = screen.pixel_bytes_received();
        assert_is_dark(&screen);
        assert_eq!(screen.protocol_violations(), 0);
        screen.set_link_throttled(false);
        resume(&harness);
        assert_is_lit_with(&screen, &build_native_frame(&changed));
        // Only a sleep that really came in the middle proves anything.
        let has_hit_the_middle = match DARK_SCREEN_METHOD {
            DarkScreenMethod::BacklightOff => bytes_when_dark < FULL_FRAME_BYTES,
            DarkScreenMethod::BlackFill => bytes_before_suspend < FULL_FRAME_BYTES,
        };
        if has_hit_the_middle {
            return;
        }
    }
    panic!("the sleep never came in the middle of the redraw in {STALL_ATTEMPTS} attempts");
}

#[test]
fn frames_published_while_asleep_are_not_sent_and_the_wake_up_draws_the_second_one() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    suspend(&harness);
    screen.reset_counters();

    harness.screen().publish_frame(solid_frame(0x1111));
    harness.screen().publish_frame(solid_frame(0x2222));

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_is_dark(&screen);
    assert_eq!(screen.pixel_bytes_received(), 0);
    assert_eq!(screen.protocol_violations(), 0);
    resume(&harness);
    assert_is_lit_with(&screen, &build_native_frame(&solid_frame(0x2222)));
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
}

#[test]
fn a_resume_lights_the_screen_with_one_full_redraw_also_for_several_events_close_together() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    suspend(&harness);
    screen.sleep();
    screen.resume();
    screen.reset_counters();
    let first_event_at = Instant::now();

    harness.power_events().send(PowerEvent::Resumed);
    harness.power_events().send(PowerEvent::Resumed);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert_is_lit_with(&screen, &start_picture());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    resume(&harness);
    // Only inside the window is a repeat merged; a busy machine may have taken longer.
    if first_event_at.elapsed() < RESUME_MERGE_WINDOW {
        assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    }
    assert_is_lit_with(&screen, &start_picture());
}

#[test]
fn a_resume_without_a_suspend_connects_afresh_with_one_full_redraw() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    assert_is_lit_with(&screen, &start_picture());
    screen.reset_counters();

    resume(&harness);

    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_is_lit_with(&screen, &start_picture());
}

#[test]
fn the_tray_icon_does_not_change_over_a_normal_sleep_and_wake_up() {
    let harness = start_idle_core();
    harness.tray_icon().wait_for_view_count(1);

    suspend(&harness);
    resume(&harness);

    let_the_engine_catch_up(&harness);
    assert_eq!(harness.tray_icon().shown_views().len(), 1);
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
}

#[test]
fn the_tray_icon_does_not_change_when_the_cable_is_replugged_while_the_pc_sleeps() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    harness.tray_icon().wait_for_view_count(1);

    suspend(&harness);
    screen.replug("SIM2");
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    resume(&harness);

    let_the_engine_catch_up(&harness);
    assert_eq!(harness.tray_icon().shown_views().len(), 1);
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
    assert_is_lit_with(&screen, &start_picture());
}

#[test]
fn a_screen_gone_after_the_resume_is_searched_for_reported_only_after_the_grace_and_found_again() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    harness.tray_icon().wait_for_view_count(1);
    suspend(&harness);
    screen.unplug();
    let resumed_at = Instant::now();

    harness.power_events().send(PowerEvent::Resumed);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert!(!screen.is_port_open());
    // Only a check made well inside the grace proves that the loss was withheld.
    if resumed_at.elapsed() < INSIDE_THE_GRACE {
        assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
        let_the_engine_catch_up(&harness);
        assert_eq!(harness.tray_icon().shown_views().len(), 1);
    }
    harness.wait_for_screen_status(&ScreenStatus::Searching, SLOW_IDLE_LIMIT);
    assert!(
        resumed_at.elapsed() >= RESUME_STATUS_GRACE,
        "the loss was reported after {:?}",
        resumed_at.elapsed()
    );
    screen.reset_counters();
    screen.replug("SIM2");
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness.wait_for_screen_status(&ScreenStatus::Simulated, IDLE_LIMIT);
    assert_is_lit_with(&screen, &start_picture());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
}

#[test]
fn a_screen_back_late_but_inside_the_grace_is_drawn_once_and_the_tray_icon_never_changes() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    harness.tray_icon().wait_for_view_count(1);
    suspend(&harness);
    screen.unplug();
    let resumed_at = Instant::now();
    resume(&harness);
    assert!(!screen.is_port_open());
    screen.reset_counters();

    screen.replug("SIM2");

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness.wait_for_screen_status(&ScreenStatus::Simulated, IDLE_LIMIT);
    assert_is_lit_with(&screen, &start_picture());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    // Only a Screen back inside the grace was never reported lost.
    if resumed_at.elapsed() < RESUME_STATUS_GRACE {
        let_the_engine_catch_up(&harness);
        assert_eq!(harness.tray_icon().shown_views().len(), 1);
    }
}
