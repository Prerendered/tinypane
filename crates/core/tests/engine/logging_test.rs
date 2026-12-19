// Covers what reaches the log.

use std::fs;
use std::panic;

use tinypane_core::constants::log::{LOG_FILE_PATH, MAX_LOG_FILE_BYTES};
use tinypane_core::engine::log_file::LogFile;
use tinypane_core::engine::logging::{build_log_subscriber, install_panic_hook};

use crate::tools::core_harness::lock_panicking_tests;
use crate::tools::log_capture::capture_logs;
use crate::tools::temp_data_folder::TempDataFolder;

fn log_into_a_file(is_copied_to_stderr: bool, log: impl FnOnce()) -> String {
    let temp = TempDataFolder::create();
    let log_path = temp.path().join(LOG_FILE_PATH);
    let subscriber = build_log_subscriber(
        LogFile::new(log_path.clone(), MAX_LOG_FILE_BYTES),
        is_copied_to_stderr,
    );

    tracing::subscriber::with_default(subscriber, log);

    fs::read_to_string(log_path).unwrap()
}

#[test]
fn info_warn_and_error_reach_the_file_and_debug_does_not() {
    let text = log_into_a_file(false, || {
        tracing::info!("an info line");
        tracing::warn!("a warn line");
        tracing::error!("an error line");
        tracing::debug!("a debug line");
        tracing::trace!("a trace line");
    });

    assert!(text.contains("an info line"));
    assert!(text.contains("a warn line"));
    assert!(text.contains("an error line"));
    assert!(!text.contains("a debug line"));
    assert!(!text.contains("a trace line"));
}

#[test]
fn each_event_is_one_line_with_its_level() {
    let text = log_into_a_file(false, || {
        tracing::info!("first");
        tracing::warn!("second");
        tracing::error!("third");
    });

    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("INFO") && lines[0].contains("first"));
    assert!(lines[1].contains("WARN") && lines[1].contains("second"));
    assert!(lines[2].contains("ERROR") && lines[2].contains("third"));
}

#[test]
fn the_file_has_no_colour_codes() {
    let text = log_into_a_file(false, || {
        tracing::error!("an error line");
        tracing::warn!("a warn line");
    });

    assert!(!text.contains('\u{1b}'));
}

#[test]
fn text_from_outside_with_a_line_break_cannot_forge_a_line() {
    let text = log_into_a_file(false, || {
        let outside = "harmless\nERROR forged line";
        tracing::warn!(reason = ?outside, "setting refused");
    });

    assert_eq!(text.lines().count(), 1, "{text:?}");
}

#[test]
fn copy_to_stderr_still_writes_the_file() {
    let text = log_into_a_file(true, || {
        tracing::info!("copied line");
    });

    assert!(text.contains("copied line"));
}

#[test]
fn log_that_cannot_be_written_does_not_panic_the_caller() {
    let temp = TempDataFolder::create();
    let log_path = temp.path().join(LOG_FILE_PATH);
    fs::create_dir_all(&log_path).unwrap();
    let subscriber = build_log_subscriber(LogFile::new(log_path, MAX_LOG_FILE_BYTES), false);

    tracing::subscriber::with_default(subscriber, || {
        tracing::error!("nowhere to go");
    });
}

#[test]
fn caught_panic_with_a_line_break_is_one_error_event_with_thread_and_location() {
    let _guard = lock_panicking_tests();
    let previous_hook = panic::take_hook();
    install_panic_hook();

    let (_, lines) = capture_logs(|| {
        let _ = panic::catch_unwind(|| {
            panic!("first line\nsecond line");
        });
    });

    panic::set_hook(previous_hook);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(line.starts_with("ERROR"));
    assert!(line.contains(r"first line\nsecond line"), "{line}");
    assert!(line.contains("logging_test.rs"), "{line}");
    let thread = std::thread::current();
    assert!(line.contains(thread.name().unwrap()), "{line}");
    assert!(!line.contains('\n'));
}
