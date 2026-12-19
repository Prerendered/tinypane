// Covers the thread that holds the Screen transport: its Frame slot, its stop and its faults.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_driver::ScreenDriver;
use tinypane_core::features::screen::screen_thread::{ScreenThread, spawn_screen_thread};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::Brightness;

use crate::tools::core_harness::lock_panicking_tests;
use crate::tools::faulty_connector::FaultyConnector;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::log_capture::capture_logs;

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// For a pass over the throttled link, which takes 1.4 s a Full redraw when nothing disturbs it.
const SLOW_IDLE_LIMIT: Duration = Duration::from_secs(60);

fn colour(value: u16) -> Rgb565 {
    Rgb565::from_bytes(value.to_le_bytes())
}

fn solid_frame(orientation: Orientation, value: u16) -> Frame {
    let mut frame = Frame::new(orientation);
    let (width, height) = (frame.width(), frame.height());
    fill_frame_area(&mut frame, 0, 0, width, height, colour(value));
    frame
}

fn start(screen: &SimulatedScreen) -> ScreenThread {
    spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT).unwrap()
}

fn start_idle(screen: &SimulatedScreen) -> ScreenThread {
    let thread = start(screen);
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
}

/// Polls an observable condition; the poll is not a way to order events, only to see one.
fn wait_until(limit: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !condition() {
        assert!(Instant::now() < deadline, "the condition never held");
        thread::yield_now();
    }
}

#[test]
fn after_spawn_and_idle_with_no_frame_the_screen_is_on_with_the_brightness_and_the_port_open() {
    let screen = SimulatedScreen::new();

    let thread = start_idle(&screen);

    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert!(screen.is_port_open());
    assert_eq!(screen.pixel_bytes_received(), 0);
    thread.stop();
}

#[test]
fn a_given_brightness_reaches_the_screen() {
    let screen = SimulatedScreen::new();
    let brightness = Brightness::from_percent(100).unwrap();

    let thread = spawn_screen_thread(Box::new(screen.clone()), brightness).unwrap();
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.brightness(), Some(brightness));
    thread.stop();
}

#[test]
fn publishing_gives_a_full_redraw_the_same_frame_sends_nothing_and_one_pixel_sends_a_tile() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    let frame = solid_frame(Orientation::Portrait, 0x1234);

    thread.handle().publish_frame(frame.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert!(screen.picture() == build_native_frame(&frame));

    thread.handle().publish_frame(frame.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);

    let mut changed = frame;
    changed.set_pixel(3, 5, colour(0x4321));
    thread.handle().publish_frame(changed.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES + 128);
    assert!(screen.picture() == build_native_frame(&changed));
    assert_eq!(screen.protocol_violations(), 0);
    thread.stop();
}

#[test]
fn a_landscape_frame_shows_as_its_rotated_native_frame() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    let mut frame = solid_frame(Orientation::Landscape, 0x0F0F);
    fill_frame_area(&mut frame, 0, 0, 40, 40, colour(0xF800));
    fill_frame_area(
        &mut frame,
        SCREEN_HEIGHT - 40,
        SCREEN_WIDTH - 40,
        40,
        40,
        colour(0x001F),
    );

    thread.handle().publish_frame(frame.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(screen.protocol_violations(), 0);
    thread.stop();
}

#[test]
fn stop_returns_closes_the_port_and_leaves_a_clone_harmless() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    let handle = thread.handle().clone();

    thread.stop();

    assert!(!screen.is_port_open());
    handle.publish_frame(solid_frame(Orientation::Portrait, 0x1111));
    assert!(handle.wait_until_idle(Duration::ZERO));
}

/// How often a stop that came too late (the stalled test thread let the whole redraw finish) is
/// tried again.
const STOP_ATTEMPTS: usize = 5;

#[test]
fn stop_in_the_middle_of_a_throttled_full_redraw_leaves_no_picture_half_sent() {
    for _ in 0..STOP_ATTEMPTS {
        let screen = SimulatedScreen::new();
        let thread = start_idle(&screen);
        screen.set_link_throttled(true);
        thread
            .handle()
            .publish_frame(solid_frame(Orientation::Portrait, 0x2222));
        wait_until(SLOW_IDLE_LIMIT, || screen.pixel_bytes_received() > 0);

        thread.stop();

        assert!(!screen.is_port_open());
        assert_eq!(screen.protocol_violations(), 0);
        screen.set_link_throttled(false);
        let mut transport = screen.open_transport().unwrap();
        RevisionADriver.turn_screen_off(&mut *transport).unwrap();
        assert!(!screen.is_backlight_on());
        // Only a stop that really came in the middle proves anything about the picture.
        if screen.pixel_bytes_received() < FULL_FRAME_BYTES {
            return;
        }
    }
    panic!("stop never came in the middle of the redraw in {STOP_ATTEMPTS} attempts");
}

#[test]
fn dropping_a_screen_thread_without_stop_closes_the_port() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    assert!(screen.is_port_open());

    drop(thread);

    assert!(!screen.is_port_open());
}

#[test]
fn no_screen_at_start_keeps_the_thread_alive() {
    let screen = SimulatedScreen::new();
    screen.unplug();

    let thread = start(&screen);

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x3333));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert!(!screen.is_port_open());
    assert_eq!(screen.pixel_bytes_received(), 0);
    thread.stop();
}

#[test]
fn a_busy_port_at_start_keeps_the_thread_alive() {
    let screen = SimulatedScreen::new();
    screen.set_port_busy(true);

    let thread = start(&screen);

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x4444));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(screen.pixel_bytes_received(), 0);
    thread.stop();
}

#[test]
fn an_unplug_while_running_is_survived() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    screen.unplug();

    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x5555));

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x6666));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.stop();
}

#[test]
fn wait_until_idle_is_false_during_a_throttled_pass_and_true_after_it_for_every_waiter() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    screen.set_link_throttled(true);
    let handle = thread.handle().clone();

    handle.publish_frame(solid_frame(Orientation::Portrait, 0x7777));

    assert!(!handle.wait_until_idle(Duration::ZERO));
    let second_waiter = {
        let handle = handle.clone();
        thread::spawn(move || handle.wait_until_idle(SLOW_IDLE_LIMIT))
    };
    assert!(handle.wait_until_idle(SLOW_IDLE_LIMIT));
    assert!(second_waiter.join().unwrap());
    assert!(handle.wait_until_idle(Duration::ZERO));
    thread.stop();
}

#[test]
fn a_write_that_never_returns_holds_up_nobody() {
    let (connector, hang) = FaultyConnector::hanging(5);
    let thread = spawn_screen_thread(Box::new(connector), Brightness::DEFAULT).unwrap();
    let handle = thread.handle().clone();

    handle.publish_frame(solid_frame(Orientation::Portrait, 0x1000));
    hang.wait_until_reached(IDLE_LIMIT);

    let (done_sender, done_receiver) = mpsc::channel();
    let publisher = {
        let handle = handle.clone();
        thread::spawn(move || {
            for value in 0..10 {
                handle.publish_frame(solid_frame(Orientation::Portrait, 0x2000 + value));
            }
            let _ = done_sender.send(());
        })
    };
    done_receiver
        .recv_timeout(IDLE_LIMIT)
        .expect("a publish waited for the hanging write");
    publisher.join().unwrap();
    assert!(!handle.wait_until_idle(Duration::ZERO));

    let (stopped_sender, stopped_receiver) = mpsc::channel();
    let stopper = thread::spawn(move || {
        let _ = stopped_sender.send(capture_logs(|| thread.stop()));
    });
    let ((), lines) = stopped_receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("stop did not return");
    stopper.join().unwrap();

    let warnings: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("WARN"))
        .collect();
    assert_eq!(warnings.len(), 1, "{lines:?}");
    assert!(
        warnings[0].contains("the screen thread did not stop in time"),
        "{warnings:?}"
    );
    assert!(!hang.is_transport_dropped());

    hang.release();

    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert!(hang.is_transport_dropped());
}

#[test]
fn a_panic_in_one_pass_is_survived() {
    let _guard = lock_panicking_tests();
    let thread =
        spawn_screen_thread(Box::new(FaultyConnector::new(5)), Brightness::DEFAULT).unwrap();
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x1111));

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x2222));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.stop();
}

#[test]
fn many_publishers_at_once_end_with_the_last_frame_published_after_they_finished() {
    let screen = SimulatedScreen::new();
    let thread = start_idle(&screen);
    let publishers: Vec<_> = (0..4u16)
        .map(|index| {
            let handle = thread.handle().clone();
            thread::spawn(move || {
                for step in 0..50u16 {
                    handle.publish_frame(solid_frame(Orientation::Portrait, index * 1000 + step));
                }
            })
        })
        .collect();
    for publisher in publishers {
        publisher.join().unwrap();
    }
    let last = solid_frame(Orientation::Portrait, 0x7FFF);

    thread.handle().publish_frame(last.clone());

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&last));
    assert_eq!(screen.protocol_violations(), 0);
    thread.stop();
}

#[test]
fn a_publish_racing_with_stop_neither_panics_nor_leaves_the_port_open() {
    for round in 0..20u16 {
        let screen = SimulatedScreen::new();
        let thread = start_idle(&screen);
        let handle = thread.handle().clone();
        let is_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let publisher = {
            let is_done = std::sync::Arc::clone(&is_done);
            thread::spawn(move || {
                let mut step = 0u16;
                while !is_done.load(std::sync::atomic::Ordering::SeqCst) {
                    handle.publish_frame(solid_frame(Orientation::Portrait, round * 100 + step));
                    step = (step + 1) % 100;
                }
            })
        };

        thread.stop();

        is_done.store(true, std::sync::atomic::Ordering::SeqCst);
        publisher.join().unwrap();
        assert!(!screen.is_port_open());
        assert_eq!(screen.protocol_violations(), 0);
    }
}

#[test]
fn stop_straight_after_spawn_closes_the_port_whatever_the_connect_had_reached() {
    for _ in 0..50 {
        let screen = SimulatedScreen::new();
        let thread = start(&screen);

        thread.stop();

        assert!(!screen.is_port_open());
        assert_eq!(screen.protocol_violations(), 0);
    }
}

#[test]
fn a_panic_during_connect_is_survived() {
    let _guard = lock_panicking_tests();
    let thread =
        spawn_screen_thread(Box::new(FaultyConnector::new(2)), Brightness::DEFAULT).unwrap();

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x1111));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.stop();
}
