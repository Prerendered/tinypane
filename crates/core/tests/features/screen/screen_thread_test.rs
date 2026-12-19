// Covers the thread that holds the Screen transport: its Frame slot, its stop and its faults.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{
    HELLO_REPLY, SCREEN_HEIGHT, SCREEN_PRODUCT_ID, SCREEN_SEARCH_FIRST_DELAY, SCREEN_VENDOR_ID,
    SCREEN_WIDTH,
};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_driver::ScreenDriver;
use tinypane_core::features::screen::screen_thread::{
    ScreenHandle, ScreenThread, spawn_screen_thread,
};
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, ScreenStatus};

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
    spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT, |_| {}).unwrap()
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

    let thread = spawn_screen_thread(Box::new(screen.clone()), brightness, |_| {}).unwrap();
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
    let thread = spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, |_| {}).unwrap();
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
    let thread =
        spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, log.callback()).unwrap();
    (thread, log)
}

fn start_connector(connector: impl ScreenConnector + 'static) -> ScreenThread {
    spawn_screen_thread(Box::new(connector), Brightness::DEFAULT, |_| {}).unwrap()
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
    let thread = spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT, move |_| {
        counting_calls.fetch_add(1, Ordering::SeqCst);
        panic!("the callback panics");
    })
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
    let thread =
        spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT, callback).unwrap();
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
