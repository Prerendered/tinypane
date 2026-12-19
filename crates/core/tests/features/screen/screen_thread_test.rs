// Covers the thread that holds the Screen transport: its Frame slot, its stop and its faults.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::power::RESUME_MERGE_WINDOW;
use tinypane_core::constants::screen::{
    HELLO_REPLY, SCREEN_HEIGHT, SCREEN_PRODUCT_ID, SCREEN_SEARCH_FIRST_DELAY, SCREEN_VENDOR_ID,
    SCREEN_WIDTH,
};
use tinypane_core::features::screen::command_packet::parse_command;
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_driver::ScreenDriver;
use tinypane_core::features::screen::screen_thread::{
    ScreenHandle, ScreenThread, spawn_screen_thread,
};
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::{
    SimulatedScreen, SimulatedScreenTransport,
};
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, Command, DarkScreenMethod, ScreenStatus};

use crate::tools::core_harness::lock_panicking_tests;
use crate::tools::faulty_connector::FaultyConnector;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::log_capture::capture_logs;
use crate::tools::recording_transport::RecordingTransport;
use crate::tools::scripted_connector::ScriptedConnector;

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
    spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT, None, |_| {}).unwrap()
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

    let thread = spawn_screen_thread(Box::new(screen.clone()), brightness, None, |_| {}).unwrap();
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
    let thread =
        spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, None, |_| {}).unwrap();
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
    let thread = spawn_screen_thread(
        Box::new(FaultyConnector::new(5)),
        Brightness::DEFAULT,
        None,
        |_| {},
    )
    .unwrap();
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
    let thread = spawn_screen_thread(
        Box::new(FaultyConnector::new(2)),
        Brightness::DEFAULT,
        None,
        |_| {},
    )
    .unwrap();

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x1111));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.stop();
}

/// The statuses a screen thread reported, in order, and a way to wait for the next ones without
/// polling.
#[derive(Default)]
struct StatusLog {
    statuses: Mutex<Vec<ScreenStatus>>,
    changed: Condvar,
}

impl StatusLog {
    fn callback(self: &Arc<Self>) -> impl FnMut(ScreenStatus) + Send + 'static {
        let log = Arc::clone(self);
        move |status| {
            log.statuses.lock().unwrap().push(status);
            log.changed.notify_all();
        }
    }

    fn list(&self) -> Vec<ScreenStatus> {
        self.statuses.lock().unwrap().clone()
    }

    /// Fails the test, with what was reported, when `condition` does not hold in `IDLE_LIMIT`.
    fn wait_until(&self, condition: impl Fn(&[ScreenStatus]) -> bool) -> Vec<ScreenStatus> {
        let (statuses, result) = self
            .changed
            .wait_timeout_while(self.statuses.lock().unwrap(), IDLE_LIMIT, |statuses| {
                !condition(statuses)
            })
            .unwrap();
        assert!(!result.timed_out(), "the statuses were {statuses:?}");
        statuses.clone()
    }
}

fn start_logging(connector: impl ScreenConnector + 'static) -> (ScreenThread, Arc<StatusLog>) {
    let log = Arc::new(StatusLog::default());
    let thread = spawn_screen_thread(
        Box::new(connector),
        Brightness::DEFAULT,
        None,
        log.callback(),
    )
    .unwrap();
    (thread, log)
}

fn start_connector(connector: impl ScreenConnector + 'static) -> ScreenThread {
    spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, None, |_| {}).unwrap()
}

fn build_not_found() -> ScreenTransportError {
    ScreenTransportError::NotFound {
        vendor_id: SCREEN_VENDOR_ID,
        product_id: SCREEN_PRODUCT_ID,
    }
}

fn busy(port_name: &str) -> ScreenStatus {
    ScreenStatus::PortBusy {
        port_name: port_name.to_string(),
    }
}

fn build_failing_transport() -> Box<dyn ScreenTransport> {
    Box::new(
        RecordingTransport::new()
            .answering(&HELLO_REPLY)
            .failing_at_write(5),
    )
}

#[test]
fn the_status_is_searching_until_the_first_attempt_is_over() {
    let (release_sender, release_receiver) = mpsc::channel::<()>();
    let connector = ScriptedConnector::new(move |_| {
        let _ = release_receiver.recv_timeout(IDLE_LIMIT);
        Err(build_not_found())
    });

    let (thread, log) = start_logging(connector);

    assert_eq!(thread.handle().screen_status(), ScreenStatus::Searching);
    assert_eq!(log.list(), []);
    release_sender.send(()).unwrap();
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [ScreenStatus::Searching]);
    thread.stop();
}

#[test]
fn starting_with_no_screen_keeps_the_thread_searching_until_one_is_plugged_in() {
    let screen = SimulatedScreen::new();
    screen.unplug();

    let (thread, log) = start_logging(screen.clone());

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [ScreenStatus::Searching]);
    assert_eq!(thread.handle().screen_status(), ScreenStatus::Searching);
    screen.replug("SIM2");
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(
        log.list(),
        [ScreenStatus::Searching, ScreenStatus::Simulated]
    );
    assert_eq!(thread.handle().screen_status(), ScreenStatus::Simulated);
    assert!(screen.is_port_open());
    thread.stop();
}

#[test]
fn a_busy_port_at_start_and_then_an_unplug_report_busy_and_then_searching() {
    let screen = SimulatedScreen::new();
    screen.set_port_busy(true);
    let (thread, log) = start_logging(screen.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [busy("SIM1")]);

    screen.unplug();

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [busy("SIM1"), ScreenStatus::Searching]);
    assert_eq!(thread.handle().screen_status(), ScreenStatus::Searching);
    thread.stop();
}

#[test]
fn a_normal_start_reports_the_simulated_status_once_and_never_for_a_stop() {
    for has_frame in [false, true] {
        let screen = SimulatedScreen::new();
        let frame = solid_frame(Orientation::Portrait, 0x2468);
        let (thread, log) = start_logging(screen.clone());
        if has_frame {
            thread.handle().publish_frame(frame.clone());
        }

        assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

        assert_eq!(log.list(), [ScreenStatus::Simulated], "frame {has_frame}");
        assert_eq!(thread.handle().screen_status(), ScreenStatus::Simulated);
        if has_frame {
            assert!(screen.picture() == build_native_frame(&frame));
        }
        let handle = thread.handle().clone();
        thread.stop();
        assert_eq!(log.list(), [ScreenStatus::Simulated], "frame {has_frame}");
        assert_eq!(handle.screen_status(), ScreenStatus::Simulated);
    }
}

#[test]
fn an_equal_status_is_not_reported_twice_and_a_busy_port_under_another_name_is_new() {
    let screen = SimulatedScreen::new();
    screen.unplug();
    let (thread, log) = start_logging(screen.clone());
    let handle = thread.handle().clone();
    assert!(handle.wait_until_idle(IDLE_LIMIT));

    for _ in 0..3 {
        handle.request_search();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
    }

    assert_eq!(log.list(), [ScreenStatus::Searching]);
    screen.set_port_busy(true);
    screen.replug("SIM2");
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    handle.request_search();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [ScreenStatus::Searching, busy("SIM2")]);
    screen.replug("SIM3");
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(
        log.list(),
        [ScreenStatus::Searching, busy("SIM2"), busy("SIM3")]
    );
    thread.stop();
}

#[test]
fn a_connector_that_keeps_the_default_status_reports_connected() {
    let screen = SimulatedScreen::new();
    let source = screen.clone();
    let connector = ScriptedConnector::new(move |_| Ok(Box::new(source.connect()?)));

    let (thread, log) = start_logging(connector);

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(log.list(), [ScreenStatus::Connected]);
    assert!(screen.is_port_open());
    thread.stop();
}

#[test]
fn without_a_screen_the_next_attempt_comes_by_itself_and_not_before_the_first_delay() {
    let (sender, receiver) = mpsc::channel();
    let connector = ScriptedConnector::new(move |number| {
        let _ = sender.send((number, Instant::now()));
        Err(build_not_found())
    });
    let attempts = connector.attempts();
    let started = Instant::now();
    let thread = start_connector(connector);
    let handle = thread.handle().clone();

    let (first, _) = receiver.recv_timeout(IDLE_LIMIT).expect("no first attempt");
    let (second, second_at) = receiver
        .recv_timeout(IDLE_LIMIT)
        .expect("the second attempt never came by itself");

    assert_eq!((first, second), (1, 2));
    assert!(second_at - started >= SCREEN_SEARCH_FIRST_DELAY);
    let ((), lines) = capture_logs(|| thread.stop());
    let warnings: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("WARN"))
        .collect();
    assert_eq!(warnings, Vec::<&String>::new(), "stop sat out the delay");
    let attempts_at_stop = attempts.load(Ordering::SeqCst);
    handle.request_search();
    assert!(handle.wait_until_idle(Duration::ZERO));
    assert_eq!(attempts.load(Ordering::SeqCst), attempts_at_stop);
}

#[test]
fn every_request_to_search_makes_one_attempt_and_the_timer_adds_at_most_one_per_two_seconds() {
    let connector = ScriptedConnector::new(|_| Err(build_not_found()));
    let attempts = connector.attempts();
    let started = Instant::now();
    let thread = start_connector(connector);
    let handle = thread.handle().clone();
    assert!(handle.wait_until_idle(IDLE_LIMIT));

    for _ in 0..3 {
        handle.request_search();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
    }

    let made = attempts.load(Ordering::SeqCst);
    let timer_allowance =
        (started.elapsed().as_secs() / SCREEN_SEARCH_FIRST_DELAY.as_secs()) as u32;
    assert!(made >= 4, "{made} attempts");
    assert!(made <= 4 + timer_allowance, "{made} attempts");
    thread.stop();
}

#[test]
fn a_connection_that_takes_no_picture_backs_off_like_one_that_never_opens() {
    let _guard = lock_panicking_tests();
    let (sender, receiver) = mpsc::channel::<(usize, u32, Instant)>();
    let failing_sender = sender.clone();
    let failing_write = ScriptedConnector::new(move |number| {
        let _ = failing_sender.send((0, number, Instant::now()));
        Ok(build_failing_transport())
    });
    let panicking_sender = sender.clone();
    let panicking_source = FaultyConnector::new(5);
    let panicking_write = ScriptedConnector::new(move |number| {
        let _ = panicking_sender.send((1, number, Instant::now()));
        panicking_source.open_transport()
    });
    let panicking_prepare_source = FaultyConnector::new(2);
    let panicking_prepare = ScriptedConnector::new(move |number| {
        let _ = sender.send((2, number, Instant::now()));
        panicking_prepare_source.open_transport()
    });
    let started = Instant::now();
    let threads: Vec<(ScreenThread, Arc<StatusLog>)> = [
        start_logging(failing_write),
        start_logging(panicking_write),
        start_logging(panicking_prepare),
    ]
    .into_iter()
    .collect();
    for (thread, _) in &threads {
        thread
            .handle()
            .publish_frame(solid_frame(Orientation::Portrait, 0x3A3A));
    }

    let mut third_attempts: [Option<Instant>; 3] = [None; 3];
    while third_attempts.iter().any(Option::is_none) {
        let (which, number, at) = receiver
            .recv_timeout(IDLE_LIMIT)
            .expect("a third attempt never came");
        if number == 3 {
            third_attempts[which] = Some(at);
        }
    }

    for (which, third_at) in third_attempts.into_iter().enumerate() {
        let waited = third_at.unwrap() - started;
        assert!(
            waited >= Duration::from_secs(6),
            "connector {which}: the third attempt came after {waited:?}"
        );
    }
    for (which, (thread, log)) in threads.iter().enumerate() {
        assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
        let statuses = log.list();
        assert!(
            statuses == [ScreenStatus::Searching]
                || statuses == [ScreenStatus::Connected, ScreenStatus::Searching],
            "connector {which}: {statuses:?}"
        );
    }
}

#[test]
fn a_lost_connection_is_searched_for_by_itself_and_not_before_the_first_delay() {
    let screen = SimulatedScreen::new();
    let source = screen.clone();
    let connector = ScriptedConnector::new(move |number| {
        if number == 1 {
            Ok(build_failing_transport())
        } else {
            Ok(Box::new(source.connect()?))
        }
    });
    let attempts = connector.attempts();
    let frame = solid_frame(Orientation::Portrait, 0x6B6B);
    let started = Instant::now();
    let (thread, log) = start_logging(connector);

    thread.handle().publish_frame(frame.clone());

    let statuses = log.wait_until(|statuses| {
        statuses.last() == Some(&ScreenStatus::Connected)
            && statuses.contains(&ScreenStatus::Searching)
    });
    assert!(
        started.elapsed() >= SCREEN_SEARCH_FIRST_DELAY,
        "{statuses:?}"
    );
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(screen.protocol_violations(), 0);
    thread.stop();
}

#[test]
fn a_request_to_search_on_a_healthy_screen_changes_nothing() {
    let screen = SimulatedScreen::new();
    let source = screen.clone();
    let connector = ScriptedConnector::new(move |_| Ok(Box::new(source.connect()?)));
    let attempts = connector.attempts();
    let frame = solid_frame(Orientation::Portrait, 0x1F1F);
    let (thread, log) = start_logging(connector);
    let handle = thread.handle().clone();
    handle.publish_frame(frame.clone());
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);

    for _ in 0..3 {
        handle.request_search();
    }

    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(log.list(), [ScreenStatus::Connected]);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(screen.picture() == build_native_frame(&frame));
    assert!(screen.is_port_open());
    thread.stop();
}

#[test]
fn a_request_to_search_in_the_middle_of_a_throttled_full_redraw_does_not_interrupt_it() {
    for _ in 0..STOP_ATTEMPTS {
        let screen = SimulatedScreen::new();
        let thread = start_idle(&screen);
        let handle = thread.handle().clone();
        screen.set_link_throttled(true);
        let frame = solid_frame(Orientation::Portrait, 0x2D2D);
        handle.publish_frame(frame.clone());
        wait_until(SLOW_IDLE_LIMIT, || screen.pixel_bytes_received() > 0);
        let bytes_at_request = screen.pixel_bytes_received();

        handle.request_search();

        assert!(handle.wait_until_idle(SLOW_IDLE_LIMIT));
        assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
        assert!(screen.picture() == build_native_frame(&frame));
        assert_eq!(screen.protocol_violations(), 0);
        thread.stop();
        // Only a request that really came in the middle proves anything.
        if bytes_at_request < FULL_FRAME_BYTES {
            return;
        }
    }
    panic!("the request never came in the middle of the redraw in {STOP_ATTEMPTS} attempts");
}

#[test]
fn a_callback_that_panics_on_every_call_costs_neither_the_picture_nor_the_port() {
    let _guard = lock_panicking_tests();
    let screen = SimulatedScreen::new();
    let calls = Arc::new(AtomicU32::new(0));
    let counting_calls = Arc::clone(&calls);
    let thread = spawn_screen_thread(
        Box::new(screen.clone()),
        Brightness::DEFAULT,
        None,
        move |_| {
            counting_calls.fetch_add(1, Ordering::SeqCst);
            panic!("the callback panics");
        },
    )
    .unwrap();
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    let frame = solid_frame(Orientation::Portrait, 0x4C4C);

    thread.handle().publish_frame(frame.clone());

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert!(screen.picture() == build_native_frame(&frame));
    assert!(screen.is_port_open());
    assert_eq!(screen.protocol_violations(), 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    thread.stop();
}

#[test]
fn the_callback_may_publish_request_a_search_and_ask_for_the_status_without_a_deadlock() {
    let screen = SimulatedScreen::new();
    let handle_cell: Arc<OnceLock<ScreenHandle>> = Arc::new(OnceLock::new());
    let observed: Arc<Mutex<Vec<(ScreenStatus, ScreenStatus)>>> = Arc::new(Mutex::new(Vec::new()));
    let frame = solid_frame(Orientation::Portrait, 0x5A5A);
    let callback = {
        let handle_cell = Arc::clone(&handle_cell);
        let observed = Arc::clone(&observed);
        let frame = frame.clone();
        move |status: ScreenStatus| {
            if let Some(handle) = handle_cell.get() {
                observed
                    .lock()
                    .unwrap()
                    .push((status, handle.screen_status()));
                handle.request_search();
                handle.publish_frame(frame.clone());
            }
        }
    };
    let thread = spawn_screen_thread(
        Box::new(screen.clone()),
        Brightness::DEFAULT,
        None,
        callback,
    )
    .unwrap();
    assert!(handle_cell.set(thread.handle().clone()).is_ok());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    screen.unplug();
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    screen.replug("SIM2");
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert!(screen.picture() == build_native_frame(&frame));
    let observed = observed.lock().unwrap().clone();
    let reported: Vec<&ScreenStatus> = observed.iter().map(|(status, _)| status).collect();
    assert!(reported.contains(&&ScreenStatus::Searching), "{observed:?}");
    assert!(reported.contains(&&ScreenStatus::Simulated), "{observed:?}");
    for (status, status_in_callback) in &observed {
        assert_eq!(status, status_in_callback);
    }
    thread.stop();
}

// ---------------------------------------------------------------------------------------------
// Going Dark, being lit again and the Recovery redraw

const METHODS: [DarkScreenMethod; 2] =
    [DarkScreenMethod::BacklightOff, DarkScreenMethod::BlackFill];
/// The colour of the Frame most of these tests draw.
const SHOWN: u16 = 0x1234;

fn start_with_interval(
    connector: impl ScreenConnector + 'static,
    recovery_interval: Option<Duration>,
) -> ScreenThread {
    spawn_screen_thread(
        Box::new(connector),
        Brightness::DEFAULT,
        recovery_interval,
        |_| {},
    )
    .unwrap()
}

/// A connector that hands out the Simulated screen and counts its attempts.
fn build_counting_connector(screen: &SimulatedScreen) -> (ScriptedConnector, Arc<AtomicU32>) {
    let source = screen.clone();
    let connector = ScriptedConnector::new(move |_| Ok(Box::new(source.connect()?)));
    let attempts = connector.attempts();
    (connector, attempts)
}

/// Fails the test unless the Screen is Dark the way `method` makes it, and its port is closed.
fn assert_is_dark(screen: &SimulatedScreen, method: DarkScreenMethod) {
    match method {
        DarkScreenMethod::BacklightOff => assert!(!screen.is_backlight_on(), "the backlight is on"),
        DarkScreenMethod::BlackFill => assert!(
            screen.picture().bytes().iter().all(|byte| *byte == 0),
            "a pixel is not black"
        ),
    }
    assert!(!screen.is_port_open(), "the port is open");
}

/// Fails the test unless the Screen is on, prepared, shows `frame` and saw no violation.
fn assert_is_lit_with(screen: &SimulatedScreen, frame: &Frame) {
    assert!(screen.picture() == build_native_frame(frame));
    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert!(screen.is_port_open());
    assert_eq!(screen.protocol_violations(), 0);
}

/// A running thread on the Simulated screen that drew `frame`, with its connection attempts counted.
fn start_showing(
    screen: &SimulatedScreen,
    frame: &Frame,
    recovery_interval: Option<Duration>,
) -> (ScreenThread, Arc<AtomicU32>) {
    let (connector, attempts) = build_counting_connector(screen);
    let thread = start_with_interval(connector, recovery_interval);
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.handle().publish_frame(frame.clone());
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_is_lit_with(screen, frame);
    (thread, attempts)
}

#[test]
fn a_darken_and_a_stop_at_once_in_the_middle_of_a_throttled_full_redraw_end_dark_with_the_port_closed()
 {
    for method in METHODS {
        let mut has_hit_the_middle = false;
        for _ in 0..STOP_ATTEMPTS {
            let screen = SimulatedScreen::new();
            let thread = start_idle(&screen);
            screen.set_link_throttled(true);
            thread
                .handle()
                .publish_frame(solid_frame(Orientation::Portrait, 0x2222));
            wait_until(SLOW_IDLE_LIMIT, || screen.pixel_bytes_received() > 0);

            thread.handle().darken_screen(method);
            let bytes_at_darken = screen.pixel_bytes_received();
            // The black fill must not take the 2.5 s a stop waits.
            screen.set_link_throttled(false);
            thread.stop();

            assert_is_dark(&screen, method);
            assert_eq!(screen.protocol_violations(), 0);
            // Only a darken that really came in the middle proves anything.
            if bytes_at_darken < FULL_FRAME_BYTES {
                has_hit_the_middle = true;
                break;
            }
        }
        assert!(
            has_hit_the_middle,
            "{method:?}: the darken never came in the middle of the redraw in {STOP_ATTEMPTS} attempts"
        );
    }
}

#[test]
fn a_second_darken_sends_nothing_and_connects_nothing() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, attempts) =
            start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
        let handle = thread.handle().clone();
        handle.darken_screen(method);
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_dark(&screen, method);
        screen.reset_counters();
        let picture_when_dark = screen.picture();

        handle.darken_screen(method);

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_dark(&screen, method);
        assert_eq!(screen.pixel_bytes_received(), 0, "{method:?}");
        assert!(screen.picture() == picture_when_dark);
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "{method:?}");
        assert_eq!(screen.protocol_violations(), 0);
        thread.stop();
    }
}

#[test]
fn a_darken_followed_by_a_light_without_a_wait_ends_lit_with_the_newest_picture() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let frame = solid_frame(Orientation::Portrait, SHOWN);
        let (thread, _) = start_showing(&screen, &frame, None);
        let handle = thread.handle().clone();

        handle.darken_screen(method);
        handle.light_screen();

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_lit_with(&screen, &frame);
        thread.stop();
    }
}

#[test]
fn a_light_followed_by_a_darken_without_a_wait_ends_dark() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, _) = start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
        let handle = thread.handle().clone();

        handle.light_screen();
        handle.darken_screen(method);

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_dark(&screen, method);
        thread.stop();
    }
}

#[test]
fn a_light_on_a_screen_that_is_not_dark_connects_afresh_and_a_repeat_inside_the_merge_window_does_not()
 {
    let screen = SimulatedScreen::new();
    let frame = solid_frame(Orientation::Portrait, SHOWN);
    let (thread, attempts) = start_showing(&screen, &frame, None);
    let handle = thread.handle().clone();
    screen.reset_counters();
    let started = Instant::now();

    handle.light_screen();

    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_is_lit_with(&screen, &frame);
    handle.light_screen();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    // Only inside the window is a repeat merged; a busy machine may have taken longer.
    if started.elapsed() < RESUME_MERGE_WINDOW {
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    }
    assert_is_lit_with(&screen, &frame);
    thread.stop();
}

#[test]
fn while_dark_nothing_is_searched_not_after_a_request_and_not_by_the_timer() {
    let screen = SimulatedScreen::new();
    let (thread, attempts) =
        start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
    let handle = thread.handle().clone();
    handle.darken_screen(DarkScreenMethod::BacklightOff);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    handle.request_search();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    // The only way to see that nothing happens is to give it the time the first delay needs.
    thread::sleep(SCREEN_SEARCH_FIRST_DELAY + Duration::from_secs(1));

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_is_dark(&screen, DarkScreenMethod::BacklightOff);
    thread.stop();
}

#[test]
fn an_unplug_and_a_replug_while_dark_report_nothing_and_the_light_draws_one_full_redraw() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let frame = solid_frame(Orientation::Portrait, SHOWN);
        let (thread, log) = start_logging(screen.clone());
        let handle = thread.handle().clone();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        handle.publish_frame(frame.clone());
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_eq!(log.list(), [ScreenStatus::Simulated]);
        handle.darken_screen(method);
        assert!(handle.wait_until_idle(IDLE_LIMIT));

        screen.unplug();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        screen.replug("SIM2");
        assert!(handle.wait_until_idle(IDLE_LIMIT));

        assert!(!screen.is_port_open(), "{method:?}");
        assert_eq!(log.list(), [ScreenStatus::Simulated], "{method:?}");
        assert_eq!(handle.screen_status(), ScreenStatus::Simulated);
        screen.reset_counters();
        handle.light_screen();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_eq!(
            screen.pixel_bytes_received(),
            FULL_FRAME_BYTES,
            "{method:?}"
        );
        assert_is_lit_with(&screen, &frame);
        assert_eq!(log.list(), [ScreenStatus::Simulated], "{method:?}");
        thread.stop();
    }
}

/// Hands out a connector whose attempt 2 darkens the Screen itself, and then does what
/// `second_attempt` decides.
fn build_darkening_connector(
    method: DarkScreenMethod,
    handle_cell: &Arc<OnceLock<ScreenHandle>>,
    second_attempt: impl Fn() -> Result<Box<dyn ScreenTransport>, ScreenTransportError> + Send + 'static,
) -> ScriptedConnector {
    let handle_cell = Arc::clone(handle_cell);
    ScriptedConnector::new(move |number| {
        // Until the test holds the handle, an attempt only fails, so a slow test thread cannot
        // let the timer make the second attempt too early.
        let Some(handle) = handle_cell.get().filter(|_| number > 1) else {
            return Err(build_not_found());
        };
        handle.darken_screen(method);
        second_attempt()
    })
}

#[test]
fn a_darken_during_an_attempt_that_connects_ends_dark_with_the_port_closed_and_no_pixel_sent() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let source = screen.clone();
        let handle_cell: Arc<OnceLock<ScreenHandle>> = Arc::new(OnceLock::new());
        let connector = build_darkening_connector(method, &handle_cell, move || {
            Ok(Box::new(source.connect()?))
        });
        let thread = start_connector(connector);
        let handle = thread.handle().clone();
        assert!(handle_cell.set(handle.clone()).is_ok());
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        handle.publish_frame(solid_frame(Orientation::Portrait, SHOWN));
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert!(!screen.is_port_open());

        handle.request_search();

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_dark(&screen, method);
        if method == DarkScreenMethod::BacklightOff {
            assert_eq!(screen.pixel_bytes_received(), 0);
        }
        assert_eq!(screen.protocol_violations(), 0);
        thread.stop();
    }
}

#[test]
fn a_darken_during_an_attempt_that_finds_the_port_busy_reports_no_new_status() {
    for method in METHODS {
        let handle_cell: Arc<OnceLock<ScreenHandle>> = Arc::new(OnceLock::new());
        let connector = build_darkening_connector(method, &handle_cell, || {
            Err(ScreenTransportError::PortBusy {
                port_name: "COM9".to_string(),
            })
        });
        let (thread, log) = start_logging(connector);
        let handle = thread.handle().clone();
        assert!(handle_cell.set(handle.clone()).is_ok());
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_eq!(log.list(), [ScreenStatus::Searching]);

        handle.request_search();

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_eq!(log.list(), [ScreenStatus::Searching], "{method:?}");
        assert_eq!(handle.screen_status(), ScreenStatus::Searching);
        thread.stop();
    }
}

/// Wraps a working transport; the write with the chosen number tells the test that it was
/// reached, waits for the test to let it go and then fails.
struct FailingAfterHang {
    inner: Box<dyn ScreenTransport>,
    write_count: usize,
    hanging_write: usize,
    reached: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
    is_dropped: Arc<AtomicBool>,
}

impl ScreenTransport for FailingAfterHang {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        self.write_count += 1;
        if self.write_count == self.hanging_write {
            let _ = self.reached.send(());
            let _ = self.release.recv_timeout(Duration::from_secs(60));
            return Err(ScreenTransportError::Disconnected {
                port_name: "SIM1".to_string(),
                source: io::Error::from(io::ErrorKind::BrokenPipe),
            });
        }
        self.inner.write_packet(bytes)
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.inner.read_reply(buffer, timeout)
    }
}

impl Drop for FailingAfterHang {
    fn drop(&mut self) {
        self.is_dropped.store(true, Ordering::SeqCst);
    }
}

#[test]
fn a_write_that_hangs_over_the_sleep_and_then_fails_reports_nothing_and_the_light_draws_the_picture()
 {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let source = screen.clone();
        let (reached_sender, reached_receiver) = mpsc::channel();
        let (release_sender, release_receiver) = mpsc::channel();
        let is_dropped = Arc::new(AtomicBool::new(false));
        let hanging_parts = Mutex::new(Some((
            reached_sender,
            release_receiver,
            Arc::clone(&is_dropped),
        )));
        let connector = ScriptedConnector::new(move |_| {
            let inner: Box<dyn ScreenTransport> = Box::new(source.connect()?);
            match hanging_parts.lock().unwrap().take() {
                // Write 4 is the first draw command, so the Screen never sees a half command.
                Some((reached, release, is_dropped)) => Ok(Box::new(FailingAfterHang {
                    inner,
                    write_count: 0,
                    hanging_write: 4,
                    reached,
                    release,
                    is_dropped,
                })),
                None => Ok(inner),
            }
        });
        let (thread, log) = start_logging(connector);
        let handle = thread.handle().clone();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        let frame = solid_frame(Orientation::Portrait, SHOWN);
        handle.publish_frame(frame.clone());
        reached_receiver
            .recv_timeout(IDLE_LIMIT)
            .expect("the write was never reached");

        handle.darken_screen(method);
        release_sender.send(()).unwrap();

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert!(is_dropped.load(Ordering::SeqCst), "{method:?}");
        assert!(!screen.is_port_open(), "{method:?}");
        assert_eq!(log.list(), [ScreenStatus::Connected], "{method:?}");
        assert_eq!(handle.screen_status(), ScreenStatus::Connected);
        handle.light_screen();
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_is_lit_with(&screen, &frame);
        assert_eq!(log.list(), [ScreenStatus::Connected], "{method:?}");
        thread.stop();
    }
}

#[test]
fn the_recovery_redraw_repeats_a_full_redraw_by_itself_and_never_more_often_than_the_interval() {
    const INTERVAL: Duration = Duration::from_millis(300);
    let screen = SimulatedScreen::new();
    let thread = start_with_interval(screen.clone(), Some(INTERVAL));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    let frame = solid_frame(Orientation::Portrait, SHOWN);
    let started = Instant::now();

    thread.handle().publish_frame(frame.clone());
    wait_until(IDLE_LIMIT, || {
        screen.pixel_bytes_received() >= 3 * FULL_FRAME_BYTES
    });

    let bytes = screen.pixel_bytes_received();
    let elapsed = started.elapsed();
    // A redraw under way counts as one.
    let redraw_count = bytes.div_ceil(FULL_FRAME_BYTES) as u128;
    assert!(
        redraw_count <= elapsed.as_millis() / INTERVAL.as_millis() + 1,
        "{redraw_count} redraws in {elapsed:?}"
    );
    thread.stop();
    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn without_an_interval_nothing_is_redrawn_by_itself() {
    let screen = SimulatedScreen::new();
    let frame = solid_frame(Orientation::Portrait, SHOWN);
    let (thread, _) = start_showing(&screen, &frame, None);

    // The only way to see that nothing happens is to give it time.
    thread::sleep(Duration::from_secs(1));

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    thread.stop();
}

#[test]
fn a_short_interval_and_no_screen_do_not_make_the_thread_spin() {
    let connector = ScriptedConnector::new(|_| Err(build_not_found()));
    let attempts = connector.attempts();
    let started = Instant::now();
    let thread = start_with_interval(connector, Some(Duration::from_millis(50)));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    thread::sleep(Duration::from_secs(1));

    let made = attempts.load(Ordering::SeqCst);
    // The attempts come at 0, 2 and 6 s; a busy machine that took longer may have seen more.
    if started.elapsed() < Duration::from_secs(6) {
        assert!(made <= 3, "{made} attempts");
    }
    thread.stop();
}

#[test]
fn no_recovery_redraw_is_made_while_dark() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, attempts) = start_showing(
            &screen,
            &solid_frame(Orientation::Portrait, SHOWN),
            Some(Duration::from_millis(100)),
        );
        let handle = thread.handle().clone();
        handle.darken_screen(method);
        assert!(handle.wait_until_idle(IDLE_LIMIT));
        screen.reset_counters();
        let attempts_when_dark = attempts.load(Ordering::SeqCst);

        // The only way to see that nothing happens is to give it several intervals.
        thread::sleep(Duration::from_millis(500));

        assert!(handle.wait_until_idle(IDLE_LIMIT));
        assert_eq!(screen.pixel_bytes_received(), 0, "{method:?}");
        assert_eq!(attempts.load(Ordering::SeqCst), attempts_when_dark);
        assert_is_dark(&screen, method);
        thread.stop();
    }
}

#[test]
fn a_darken_and_a_light_after_stop_do_not_panic_and_open_nothing() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, attempts) =
            start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
        let handle = thread.handle().clone();
        thread.stop();
        let attempts_at_stop = attempts.load(Ordering::SeqCst);

        handle.darken_screen(method);
        handle.light_screen();

        assert!(handle.wait_until_idle(Duration::ZERO));
        assert_eq!(attempts.load(Ordering::SeqCst), attempts_at_stop);
        assert!(!screen.is_port_open());
    }
}

// Darkening and stopping in one request

/// A thread whose newest Frame is still being drawn: its write is blocked in the Simulated
/// screen's hang, and the Screen has seen nothing of it.
fn start_mid_redraw(screen: &SimulatedScreen) -> ScreenThread {
    let thread = start_idle(screen);
    screen.set_write_hang(true);
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, 0x2222));
    wait_until(IDLE_LIMIT, || screen.is_write_blocked());
    thread
}

type SharedWrites = Arc<Mutex<Vec<Vec<u8>>>>;

/// Records every write and passes it on to a Simulated screen.
struct PassingTransport {
    inner: SimulatedScreenTransport,
    writes: SharedWrites,
}

impl ScreenTransport for PassingTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        self.writes.lock().unwrap().push(bytes.to_vec());
        self.inner.write_packet(bytes)
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.inner.read_reply(buffer, timeout)
    }
}

#[test]
fn darken_and_stop_in_the_middle_of_a_full_redraw_ends_dark_with_the_port_closed_both_ways() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let thread = start_mid_redraw(&screen);

        let darkener = thread::spawn(move || thread.darken_and_stop(method, IDLE_LIMIT));
        screen.set_write_hang(false);

        assert!(darkener.join().unwrap(), "{method:?}");
        assert_is_dark(&screen, method);
        assert_eq!(screen.protocol_violations(), 0, "{method:?}");
    }
}

#[test]
fn the_dark_command_of_darken_and_stop_is_the_last_write_with_the_backlight_off_method() {
    let screen = SimulatedScreen::new();
    let source = screen.clone();
    let writes: SharedWrites = Arc::default();
    let recorded = Arc::clone(&writes);
    let connector = ScriptedConnector::new(move |_| {
        Ok(Box::new(PassingTransport {
            inner: source.connect()?,
            writes: Arc::clone(&recorded),
        }))
    });
    let thread = start_with_interval(connector, None);
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread
        .handle()
        .publish_frame(solid_frame(Orientation::Portrait, SHOWN));
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert!(thread.darken_and_stop(DarkScreenMethod::BacklightOff, IDLE_LIMIT));

    let writes = writes.lock().unwrap();
    let last = writes.last().expect("nothing was written");
    assert_eq!(
        parse_command(last).map(|packet| packet.command),
        Ok(Command::ScreenOff)
    );
    assert!(!screen.is_backlight_on());
    assert!(!screen.is_port_open());
}

#[test]
fn no_light_gets_between_the_darken_and_the_stop_in_two_hundred_rounds() {
    for round in 0..200 {
        let method = METHODS[round % METHODS.len()];
        let screen = SimulatedScreen::new();
        let thread = start_idle(&screen);
        let handle = thread.handle().clone();
        let is_done = Arc::new(AtomicBool::new(false));
        let started_count = Arc::new(AtomicU32::new(0));
        let lighters: Vec<_> = (0..4)
            .map(|_| {
                let handle = handle.clone();
                let is_done = Arc::clone(&is_done);
                let started_count = Arc::clone(&started_count);
                thread::spawn(move || {
                    started_count.fetch_add(1, Ordering::SeqCst);
                    while !is_done.load(Ordering::SeqCst) {
                        handle.light_screen();
                        thread::yield_now();
                    }
                })
            })
            .collect();
        wait_until(IDLE_LIMIT, || started_count.load(Ordering::SeqCst) == 4);

        let has_stopped = thread.darken_and_stop(method, IDLE_LIMIT);

        is_done.store(true, Ordering::SeqCst);
        for lighter in lighters {
            lighter.join().unwrap();
        }
        assert!(has_stopped, "round {round}, {method:?}");
        assert_is_dark(&screen, method);
    }
}

#[test]
fn darken_and_stop_on_a_screen_that_is_dark_already_sends_and_connects_nothing() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, attempts) =
            start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
        thread.handle().darken_screen(method);
        assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
        assert_is_dark(&screen, method);
        screen.reset_counters();

        assert!(thread.darken_and_stop(method, IDLE_LIMIT), "{method:?}");

        assert_is_dark(&screen, method);
        assert_eq!(screen.pixel_bytes_received(), 0, "{method:?}");
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "{method:?}");
        assert_eq!(screen.protocol_violations(), 0);
    }
}

#[test]
fn darken_and_stop_while_searching_and_while_the_port_is_busy_ends_with_the_port_closed() {
    for method in METHODS {
        let searching = SimulatedScreen::new();
        searching.unplug();
        let busy_screen = SimulatedScreen::new();
        busy_screen.set_port_busy(true);

        for screen in [searching, busy_screen] {
            let thread = start_idle(&screen);

            assert!(thread.darken_and_stop(method, IDLE_LIMIT), "{method:?}");

            assert!(!screen.is_port_open(), "{method:?}");
        }
    }
}

#[test]
fn a_write_that_never_returns_gives_up_after_the_limit_warns_once_and_the_port_closes_by_itself() {
    const LIMIT: Duration = Duration::from_millis(200);
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let thread = start_mid_redraw(&screen);
        let started = Instant::now();

        let (has_stopped, lines) = capture_logs(|| thread.darken_and_stop(method, LIMIT));

        assert!(!has_stopped, "{method:?}");
        assert!(started.elapsed() >= LIMIT, "{method:?}");
        assert!(screen.is_port_open(), "{method:?}");
        let warnings: Vec<&String> = lines
            .iter()
            .filter(|line| line.starts_with("WARN"))
            .collect();
        assert_eq!(warnings.len(), 1, "{lines:?}");
        assert!(warnings[0].contains("did not stop in time"), "{warnings:?}");
        screen.set_write_hang(false);
        wait_until(IDLE_LIMIT, || !screen.is_port_open());
        assert_is_dark(&screen, method);
    }
}

#[test]
fn a_hung_write_that_ends_with_an_error_lets_darken_and_stop_finish_with_the_port_closed() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let thread = start_mid_redraw(&screen);
        let unplugger = {
            let screen = screen.clone();
            thread::spawn(move || screen.unplug())
        };

        let has_stopped = thread.darken_and_stop(method, IDLE_LIMIT);

        unplugger.join().unwrap();
        assert!(has_stopped, "{method:?}");
        assert!(!screen.is_port_open(), "{method:?}");
    }
}

#[test]
fn the_next_start_on_the_same_screen_lights_it_and_draws_a_full_redraw_after_either_dark_method() {
    for method in METHODS {
        let screen = SimulatedScreen::new();
        let (thread, _) = start_showing(&screen, &solid_frame(Orientation::Portrait, SHOWN), None);
        assert!(thread.darken_and_stop(method, IDLE_LIMIT), "{method:?}");
        screen.reset_counters();
        let next = solid_frame(Orientation::Portrait, 0x4321);

        let thread = start(&screen);
        thread.handle().publish_frame(next.clone());
        assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

        assert_is_lit_with(&screen, &next);
        assert_eq!(
            screen.pixel_bytes_received(),
            FULL_FRAME_BYTES,
            "{method:?}"
        );
        thread.stop();
    }
}
