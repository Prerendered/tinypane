// Replays unplugging, replugging and a busy port.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{
    SCREEN_HEIGHT, SCREEN_VARIABLE, SCREEN_WIDTH, SIMULATED_SCREEN_VALUE,
};
use tinypane_core::features::screen::screen_thread::{ScreenThread, spawn_screen_thread};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::frame::{Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, ScreenStatus};

use crate::tools::core_harness::{CoreHarness, wait_for_handle_status};
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::log_capture::install_log_capture;

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// For waits over the throttled link.
const SLOW_IDLE_LIMIT: Duration = Duration::from_secs(60);
/// A whole child process: 55 reconnects and two looks at the process.
const CHILD_LIMIT: Duration = Duration::from_secs(120);
/// How often a stall of this thread (the whole transfer ended before the unplug) is tried again.
const STALL_ATTEMPTS: usize = 5;
/// One leaked handle or thread per cycle would add 50.
const CYCLES: usize = 50;
const WARM_UP_CYCLES: usize = 5;
const ALLOWED_GROWTH: u32 = 10;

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

fn busy(port_name: &str) -> ScreenStatus {
    ScreenStatus::PortBusy {
        port_name: port_name.to_string(),
    }
}

/// Fails the test unless the Screen shows `picture`, was prepared and saw no protocol violation.
fn assert_screen_shows(screen: &SimulatedScreen, picture: &NativeFrame) {
    assert!(screen.picture() == *picture);
    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert!(screen.is_port_open());
    assert_eq!(screen.protocol_violations(), 0);
}

fn read_in_thread(mut source: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        let _ = source.read_to_string(&mut text);
        text
    })
}

/// Runs one ignored test of this file alone in a process of its own, and fails with everything it
/// printed when it ran no test, failed, crashed or hung.
fn run_in_child_process(test_name: &str) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!("flows::screen::reconnect_test::{test_name}"))
        .args(["--ignored", "--nocapture", "--test-threads=1"])
        .env(SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = read_in_thread(child.stdout.take().unwrap());
    let stderr = read_in_thread(child.stderr.take().unwrap());
    let deadline = Instant::now() + CHILD_LIMIT;
    let exit_status = loop {
        if let Some(exit_status) = child.try_wait().unwrap() {
            break exit_status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "the child test hung and was killed\n{}\n{}",
                stdout.join().unwrap(),
                stderr.join().unwrap()
            );
        }
        thread::sleep(Duration::from_millis(50));
    };
    let (stdout, stderr) = (stdout.join().unwrap(), stderr.join().unwrap());
    assert!(
        exit_status.success(),
        "the child test failed ({exit_status})\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("test result: ok. 1 passed;"),
        "the child ran no test, or not exactly one\n{stdout}\n{stderr}"
    );
}

/// The handle and thread count of this process, as Windows PowerShell reports them.
fn read_handles_and_threads() -> (u32, u32) {
    let script = format!(
        "$p = Get-Process -Id {}; Write-Output ('{{0}} {{1}}' -f $p.HandleCount, $p.Threads.Count)",
        std::process::id()
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{text}");
    let numbers: Vec<u32> = text
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    assert_eq!(numbers.len(), 2, "unexpected counts: {text:?}");
    (numbers[0], numbers[1])
}

fn run_cycles(harness: &CoreHarness, screen: &SimulatedScreen, count: usize) {
    for cycle in 0..count {
        screen.unplug();
        assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
        screen.replug(if cycle % 2 == 0 { "SIM2" } else { "SIM3" });
        assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
        assert!(screen.is_port_open(), "cycle {cycle}");
    }
}

#[test]
fn an_unplug_and_a_replug_under_another_port_name_bring_the_start_frame_back_by_itself() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    assert!(screen.picture() == start_picture());

    screen.unplug();

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Searching);
    assert!(!screen.is_port_open());
    screen.reset_counters();
    screen.replug("SIM2");
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_screen_shows(&screen, &start_picture());
}

#[test]
fn a_replug_before_the_unplug_was_handled_still_ends_with_the_picture() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();

    screen.replug("SIM2");

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness.wait_for_screen_status(&ScreenStatus::Simulated, IDLE_LIMIT);
    assert_screen_shows(&screen, &start_picture());
}

#[test]
fn a_port_that_is_busy_at_start_gets_the_picture_by_itself_when_the_other_program_lets_go() {
    let screen = SimulatedScreen::new();
    screen.set_port_busy(true);
    let thread: ScreenThread =
        spawn_screen_thread(Box::new(screen.clone()), Brightness::DEFAULT, None, |_| {}).unwrap();
    let handle = thread.handle().clone();
    handle.publish_frame(build_start_frame(Orientation::Portrait));
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(handle.screen_status(), busy("SIM1"));
    assert_eq!(screen.pixel_bytes_received(), 0);

    screen.set_port_busy(false);

    wait_for_handle_status(&handle, &ScreenStatus::Simulated, IDLE_LIMIT);
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_screen_shows(&screen, &start_picture());
    thread.stop();
}

#[test]
fn a_busy_port_in_a_running_core_is_reported_and_the_picture_returns_when_it_is_free() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();

    screen.set_port_busy(true);
    screen.replug("SIM2");

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), busy("SIM2"));
    let settings = build_runtime().block_on(harness.engine().get_settings());
    assert!(settings.is_ok());
    screen.set_port_busy(false);
    harness.screen().request_search();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
    assert_screen_shows(&screen, &start_picture());
}

#[test]
fn with_no_screen_the_engine_answers_and_frames_are_accepted_and_the_newest_is_drawn_after_a_replug()
 {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    screen.unplug();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Searching);

    let settings = build_runtime().block_on(harness.engine().get_settings());
    harness.screen().publish_frame(solid_frame(0x1111));
    harness.screen().publish_frame(solid_frame(0x2222));

    assert!(settings.is_ok());
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Searching);
    screen.replug("SIM2");
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
    assert_screen_shows(&screen, &build_native_frame(&solid_frame(0x2222)));
}

#[test]
fn an_unplug_in_the_middle_of_a_dirty_rect_still_ends_with_the_complete_newest_picture() {
    for _ in 0..STALL_ATTEMPTS {
        let harness = start_idle_core();
        let screen = harness.simulated_screen().clone();
        screen.reset_counters();
        screen.set_link_throttled(true);
        let changed = solid_frame(0x1357);
        harness.screen().publish_frame(changed.clone());
        let deadline = Instant::now() + SLOW_IDLE_LIMIT;
        while screen.pixel_bytes_received() == 0 {
            assert!(Instant::now() < deadline, "no pixel arrived");
            thread::yield_now();
        }

        screen.unplug();
        let bytes_at_unplug = screen.pixel_bytes_received();

        assert!(harness.screen().wait_until_idle(SLOW_IDLE_LIMIT));
        screen.set_link_throttled(false);
        screen.replug("SIM2");
        assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
        assert_eq!(harness.screen().screen_status(), ScreenStatus::Simulated);
        assert_screen_shows(&screen, &build_native_frame(&changed));
        let next = solid_frame(0x2468);
        harness.screen().publish_frame(next.clone());
        assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
        assert_screen_shows(&screen, &build_native_frame(&next));
        // Only an unplug that really came in the middle proves anything.
        if bytes_at_unplug < FULL_FRAME_BYTES {
            return;
        }
    }
    panic!("the unplug never came in the middle of the transfer in {STALL_ATTEMPTS} attempts");
}

#[test]
fn fifty_unplugs_and_replugs_leak_neither_handles_nor_threads() {
    run_in_child_process("fifty_unplugs_and_replugs_leak_neither_handles_nor_threads_child");
}

#[test]
#[ignore = "started by fifty_unplugs_and_replugs_leak_neither_handles_nor_threads"]
fn fifty_unplugs_and_replugs_leak_neither_handles_nor_threads_child() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    run_cycles(&harness, &screen, WARM_UP_CYCLES);
    let (handles_before, threads_before) = read_handles_and_threads();

    run_cycles(&harness, &screen, CYCLES);

    let (handles_after, threads_after) = read_handles_and_threads();
    assert!(
        handles_after < handles_before + ALLOWED_GROWTH,
        "handles grew from {handles_before} to {handles_after}"
    );
    assert!(
        threads_after < threads_before + ALLOWED_GROWTH,
        "threads grew from {threads_before} to {threads_after}"
    );
    harness.wait_for_screen_status(&ScreenStatus::Simulated, IDLE_LIMIT);
    assert_screen_shows(&screen, &start_picture());
}

#[test]
fn the_log_does_not_grow_while_searching() {
    run_in_child_process("the_log_does_not_grow_while_searching_child");
}

#[test]
#[ignore = "started by the_log_does_not_grow_while_searching"]
fn the_log_does_not_grow_while_searching_child() {
    let lines = install_log_capture();
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();

    screen.unplug();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    for _ in 0..20 {
        harness.screen().request_search();
        assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    }
    screen.replug("SIM2");
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    // The Engine runs on its own thread: idle does not mean its log lines are written.
    harness.tray_icon().wait_for_view_count(3);

    let lines = lines.lock().unwrap().clone();
    let reasons: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("the search goes on"))
        .collect();
    assert_eq!(reasons.len(), 2, "{lines:#?}");
    assert_ne!(reasons[0], reasons[1], "the same reason twice");
    assert!(reasons[0].contains("unplugged"), "{reasons:?}");
    let changes: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("the tray icon shows a new status"))
        .collect();
    assert_eq!(changes.len(), 3, "{lines:#?}");
    assert!(
        changes[0].contains("running on a simulated screen"),
        "{changes:?}"
    );
    assert!(
        changes[1].contains("searching for the screen"),
        "{changes:?}"
    );
    assert!(
        changes[2].contains("running on a simulated screen"),
        "{changes:?}"
    );
}

#[test]
fn shutting_down_while_searching_ends_the_core_and_the_screen_thread() {
    let harness = start_idle_core();
    harness.simulated_screen().unplug();
    let handle = harness.screen().clone();
    assert!(handle.wait_until_idle(IDLE_LIMIT));
    assert_eq!(handle.screen_status(), ScreenStatus::Searching);
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(harness.shut_down());
    });

    let result = receiver
        .recv_timeout(IDLE_LIMIT)
        .expect("shut_down did not return");

    assert!(result.is_ok());
    assert!(handle.wait_until_idle(Duration::ZERO));
}
