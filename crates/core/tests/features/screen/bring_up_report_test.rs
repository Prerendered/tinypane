// Checks the link speed and the lines of the report a user pastes back.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::time::Duration;

use tinypane_core::constants::bring_up_test::{REPORT_FIRST_LINE, REPORT_LAST_LINE};
use tinypane_core::features::screen::bring_up_report::{
    calculate_link_speed, format_error_chain, format_report, format_suspect_rows,
};
use tinypane_core::types::bring_up_test::BringUpFinding;

#[derive(Debug)]
struct Outer {
    source: Inner,
}

#[derive(Debug)]
struct Inner;

impl fmt::Display for Outer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the screen stopped answering on COM9")
    }
}

impl fmt::Display for Inner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the device\nis gone\r\n")
    }
}

impl Error for Inner {}

impl Error for Outer {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

fn finding(label: &str, value: &str) -> BringUpFinding {
    BringUpFinding {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

#[test]
fn a_full_frame_in_1_4_seconds_is_219_kilobytes_per_second() {
    assert_eq!(
        calculate_link_speed(307_200, Duration::from_millis(1400)),
        219
    );
}

#[test]
fn a_kilobyte_is_1000_bytes() {
    assert_eq!(calculate_link_speed(220_000, Duration::from_secs(1)), 220);
}

#[test]
fn the_link_speed_is_rounded_not_cut() {
    assert_eq!(calculate_link_speed(1499, Duration::from_secs(1)), 1);
    assert_eq!(calculate_link_speed(1500, Duration::from_secs(1)), 2);
}

#[test]
fn a_zero_time_does_not_panic_and_counts_as_one_microsecond() {
    let speed = calculate_link_speed(1000, Duration::ZERO);

    assert_eq!(speed, 1_000_000);
}

#[test]
fn no_bytes_in_no_time_is_zero() {
    assert_eq!(calculate_link_speed(0, Duration::ZERO), 0);
}

#[test]
fn suspect_rows_are_named_and_sorted_by_row() {
    let rows = BTreeSet::from([11, 10]);

    assert_eq!(
        format_suspect_rows(&rows),
        "10 (end corner), 11 (colour and byte order)"
    );
}

#[test]
fn one_suspect_row_has_no_separator() {
    assert_eq!(format_suspect_rows(&BTreeSet::from([6])), "6 (brightness)");
}

#[test]
fn no_suspect_rows_say_none() {
    assert_eq!(format_suspect_rows(&BTreeSet::new()), "none");
}

#[test]
fn an_error_with_a_source_is_one_line_with_both_texts() {
    let error = Outer { source: Inner };

    let line = format_error_chain(&error);

    assert!(line.contains("the screen stopped answering on COM9"));
    assert!(line.contains("the device"));
    assert!(line.contains("is gone"));
    assert!(!line.contains('\n') && !line.contains('\r'));
}

#[test]
fn an_error_without_a_source_is_one_line_of_its_text() {
    let line = format_error_chain(&Inner);

    assert!(line.starts_with("the device") && line.ends_with("is gone"));
    assert!(!line.contains('\n') && !line.contains('\r'));
}

#[test]
fn the_report_starts_and_ends_with_its_marker_lines() {
    let report = format_report(&[finding("Port", "COM9")], &BTreeSet::new(), true);

    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines.first(), Some(&REPORT_FIRST_LINE));
    assert_eq!(lines.last(), Some(&REPORT_LAST_LINE));
}

#[test]
fn the_report_names_the_program_and_its_version() {
    let report = format_report(&[], &BTreeSet::new(), true);

    let expected = format!("TinyPane {} Bring-up test", env!("CARGO_PKG_VERSION"));
    assert!(report.lines().any(|line| line == expected), "{report}");
}

#[test]
fn the_report_has_one_label_and_value_line_per_finding_in_order() {
    let findings = [
        finding("Port", "COM9"),
        finding("Red picture", "All red"),
        finding("Link speed", "219 KB/s (307200 bytes in 1.40 s)"),
    ];

    let report = format_report(&findings, &BTreeSet::new(), true);

    let lines: Vec<&str> = report.lines().collect();
    let positions: Vec<usize> = ["Port: COM9", "Red picture: All red"]
        .iter()
        .map(|wanted| lines.iter().position(|line| line == wanted).unwrap())
        .collect();
    assert!(positions[0] < positions[1]);
    assert!(lines.contains(&"Link speed: 219 KB/s (307200 bytes in 1.40 s)"));
}

#[test]
fn the_report_ends_with_the_suspect_rows_before_the_last_marker() {
    let rows = BTreeSet::from([10, 11]);

    let report = format_report(&[finding("Port", "COM9")], &rows, true);

    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(
        lines[lines.len() - 2],
        "Protocol rows to suspect: 10 (end corner), 11 (colour and byte order)"
    );
}

#[test]
fn a_report_without_suspect_rows_says_none() {
    let report = format_report(&[], &BTreeSet::new(), true);

    assert!(
        report
            .lines()
            .any(|line| line == "Protocol rows to suspect: none")
    );
}

#[test]
fn a_report_without_suspect_rows_and_with_a_step_unanswered_says_none_so_far() {
    let report = format_report(&[], &BTreeSet::new(), false);

    assert!(report.lines().any(
        |line| line == "Protocol rows to suspect: none so far, but not every step was answered"
    ));
    assert!(
        !report
            .lines()
            .any(|line| line == "Protocol rows to suspect: none")
    );
}

#[test]
fn suspect_rows_are_listed_the_same_when_a_step_was_not_answered() {
    let rows = BTreeSet::from([10]);

    let report = format_report(&[], &rows, false);

    assert!(
        report
            .lines()
            .any(|line| line == "Protocol rows to suspect: 10 (end corner)")
    );
    assert!(!report.contains("none"));
}
