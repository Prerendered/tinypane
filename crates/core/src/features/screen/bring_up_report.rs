// Writes the Bring-up report the user pastes back.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::constants::bring_up_test::{
    BYTES_PER_KILOBYTE, MICROSECONDS_PER_SECOND, NO_SUSPECT_ROWS, NO_SUSPECT_ROWS_SO_FAR,
    PROTOCOL_ROW_NAMES, REPORT_FIRST_LINE, REPORT_LAST_LINE, SHORTEST_MEASURED_TIME,
};
use crate::types::bring_up_test::BringUpFinding;

/// KB per second, rounded; a zero time counts as the shortest measurable one.
pub fn calculate_link_speed(byte_count: usize, elapsed: Duration) -> u64 {
    let microseconds = elapsed.max(SHORTEST_MEASURED_TIME).as_micros();
    let numerator = byte_count as u128 * MICROSECONDS_PER_SECOND;
    let denominator = microseconds * u128::from(BYTES_PER_KILOBYTE);
    u64::try_from((numerator + denominator / 2) / denominator).unwrap_or(u64::MAX)
}

pub fn format_suspect_rows(rows: &BTreeSet<u8>) -> String {
    if rows.is_empty() {
        return NO_SUSPECT_ROWS.to_owned();
    }
    let names: Vec<String> = rows
        .iter()
        .map(|row| {
            match PROTOCOL_ROW_NAMES
                .iter()
                .find(|(named_row, _)| named_row == row)
            {
                Some((_, name)) => format!("{row} ({name})"),
                None => row.to_string(),
            }
        })
        .collect();
    names.join(", ")
}

/// The error and its sources on one line. `format_exit_reason` lives in `engine/`, which a
/// feature may not call.
pub fn format_error_chain(error: &dyn std::error::Error) -> String {
    let mut reason = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(": ");
        reason.push_str(&cause.to_string());
        source = cause.source();
    }
    reason.replace(['\r', '\n'], " ").trim().to_owned()
}

/// Without Suspect rows the report says whether that covers every step, so a short run does not
/// read like a good one.
pub fn format_report(
    findings: &[BringUpFinding],
    suspect_rows: &BTreeSet<u8>,
    is_every_step_answered: bool,
) -> String {
    let rows = if suspect_rows.is_empty() && !is_every_step_answered {
        NO_SUSPECT_ROWS_SO_FAR.to_owned()
    } else {
        format_suspect_rows(suspect_rows)
    };
    let mut lines = vec![
        REPORT_FIRST_LINE.to_owned(),
        format!("TinyPane {} Bring-up test", env!("CARGO_PKG_VERSION")),
    ];
    lines.extend(
        findings
            .iter()
            .map(|finding| format!("{}: {}", finding.label, finding.value)),
    );
    lines.push(format!("Protocol rows to suspect: {rows}"));
    lines.push(REPORT_LAST_LINE.to_owned());
    lines.join("\n")
}
