// Covers the order and the time limit of a Quit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tinypane_core::engine::quit::QuitRequester;
use tinypane_core::platform::MessageLoop;
use tinypane_core::types::quit::QuitReason;

use crate::tools::fake_process_exit::FakeProcessExit;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::log_capture::capture_logs;

/// So only a real hang reaches the limit.
const ONE_HOUR: Duration = Duration::from_secs(3600);

struct Parts {
    requester: QuitRequester,
    message_loop: MessageLoop,
    tray_icon: FakeTrayIcon,
    process_exit: FakeProcessExit,
}

fn build_parts(deadline: Duration) -> Parts {
    let message_loop = MessageLoop::new().unwrap();
    let tray_icon = FakeTrayIcon::default();
    let process_exit = FakeProcessExit::default();
    let requester = QuitRequester::new(
        message_loop.stopper(),
        Arc::new(tray_icon.clone()),
        Arc::new(process_exit.clone()),
        deadline,
    );
    Parts {
        requester,
        message_loop,
        tray_icon,
        process_exit,
    }
}

fn warnings_of(lines: &[String]) -> Vec<&String> {
    lines
        .iter()
        .filter(|line| line.starts_with("WARN"))
        .collect()
}

#[test]
fn the_limit_ends_the_process_not_before_the_deadline_and_only_once() {
    let parts = build_parts(Duration::from_millis(300));
    let t0 = Instant::now();

    let (_, _lines) = capture_logs(|| parts.requester.request(QuitReason::TrayIcon));
    let exit = parts.process_exit.wait_for_exit();

    assert!(exit >= t0 + Duration::from_millis(300));
    parts.requester.request(QuitReason::TrayIcon);
    parts.requester.finish();
    assert_eq!(parts.process_exit.exits().len(), 1);
}

#[test]
fn a_quit_that_finishes_in_time_never_ends_the_process_and_the_limit_cannot_start_again() {
    let parts = build_parts(ONE_HOUR);
    parts.requester.request(QuitReason::TrayIcon);

    parts.requester.finish();

    assert!(parts.process_exit.exits().is_empty());
    assert!(!parts.requester.start_deadline());
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn a_second_request_logs_nothing_more_ends_the_loop_again_and_closes_the_menu_again() {
    let parts = build_parts(ONE_HOUR);

    let ((), lines) = capture_logs(|| {
        parts.requester.request(QuitReason::TrayIcon);
        parts.requester.request(QuitReason::SessionEnd);
    });

    let quit_lines: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("INFO") && line.contains("the core quits"))
        .collect();
    assert_eq!(quit_lines.len(), 1, "{lines:?}");
    assert!(quit_lines[0].contains("TrayIcon"), "{quit_lines:?}");
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 2);
    parts.requester.finish();
}

#[test]
fn ending_the_message_loop_alone_starts_no_limit_and_logs_nothing() {
    let parts = build_parts(ONE_HOUR);

    let ((), lines) = capture_logs(|| parts.requester.end_message_loop());

    assert!(lines.is_empty(), "{lines:?}");
    assert!(parts.message_loop.run().is_ok());
    assert_eq!(parts.tray_icon.closed_menu_count(), 1);
    assert!(parts.requester.start_deadline());
    parts.requester.finish();
    assert!(parts.process_exit.exits().is_empty());
}

#[test]
fn the_limit_starts_for_one_call_only() {
    let parts = build_parts(ONE_HOUR);

    assert!(parts.requester.start_deadline());
    assert!(!parts.requester.start_deadline());
    parts.requester.finish();
}

#[test]
fn the_time_left_is_the_whole_deadline_before_a_request_and_zero_once_it_has_passed() {
    let before = build_parts(ONE_HOUR);
    assert_eq!(before.requester.time_left(), ONE_HOUR);
    before.requester.request(QuitReason::TrayIcon);
    assert!(before.requester.time_left() <= ONE_HOUR);
    before.requester.finish();

    let short = build_parts(Duration::from_millis(1));
    let (_, _lines) = capture_logs(|| short.requester.request(QuitReason::TrayIcon));
    short.process_exit.wait_for_exit();
    assert_eq!(short.requester.time_left(), Duration::ZERO);
    short.requester.finish();
}

#[test]
fn ending_the_process_twice_ends_it_once_warns_once_and_closes_the_limit() {
    let parts = build_parts(ONE_HOUR);

    let ((), lines) = capture_logs(|| {
        parts.requester.end_process();
        parts.requester.end_process();
    });

    assert_eq!(parts.process_exit.exits().len(), 1);
    assert_eq!(warnings_of(&lines).len(), 1, "{lines:?}");
    assert!(!parts.requester.start_deadline());
}
