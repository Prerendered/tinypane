// Starts the Bring-up test on the Simulated screen only; the real one is never chosen here.

use tinypane_core::constants::bring_up_test::{
    BLUE_SQUARE_STEP, PIPED_INPUT_NOTICE, RED_QUESTION, RED_STEP, SIMULATED_NOTICE,
};
use tinypane_core::constants::screen::SIMULATED_PORT_NAME;
use tinypane_core::engine::bring_up::start_bring_up_test;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::log_capture::capture_logs;
use crate::tools::scripted_conversation::ScriptedConversation;

// Far below the 220 KB/s of the link, so a slow machine passes and a wrong unit does not.
const SLOWEST_LINK_KB_PER_SECOND: u64 = 5;
const FASTEST_LINK_KB_PER_SECOND: u64 = 230;

/// Always the Simulated screen: the real one would open a port.
fn build_simulated_options() -> StartOptions {
    StartOptions {
        subcommand: Subcommand::BringUpTest,
        data_folder_path: None,
        is_screen_simulated: true,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    }
}

/// Every number directly before a `KB/s`.
fn find_link_speeds(transcript: &str) -> Vec<u64> {
    transcript
        .match_indices(" KB/s")
        .filter_map(|(index, _)| {
            let digits: String = transcript[..index]
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<char>>()
                .into_iter()
                .rev()
                .collect();
            digits.parse().ok()
        })
        .collect()
}

fn run_first_step_then_stop() -> String {
    run_first_step_then_stop_with_input(true)
}

fn run_first_step_then_stop_with_input(is_keyboard_input: bool) -> String {
    let mut conversation = ScriptedConversation::new(|title, prompt| {
        if prompt.contains(RED_QUESTION.text) {
            Some("1".to_owned())
        } else if title == BLUE_SQUARE_STEP.title {
            Some("q".to_owned())
        } else {
            Some(String::new())
        }
    });

    let (result, _) = capture_logs(|| {
        start_bring_up_test(
            &build_simulated_options(),
            is_keyboard_input,
            &mut conversation,
        )
    });

    result.unwrap();
    conversation.transcript().to_owned()
}

#[test]
fn the_simulated_screen_is_announced_before_the_run_and_named_in_it() {
    let transcript = run_first_step_then_stop();

    assert!(transcript.contains(SIMULATED_NOTICE), "{transcript}");
    assert!(transcript.contains(SIMULATED_PORT_NAME), "{transcript}");
    let notice_at = transcript.find(SIMULATED_NOTICE).unwrap();
    let first_step_at = transcript.find(RED_STEP.title).unwrap();
    assert!(notice_at < first_step_at);
}

#[test]
fn the_throttled_simulated_link_gives_a_link_speed_near_the_real_one() {
    let transcript = run_first_step_then_stop();

    let speeds = find_link_speeds(&transcript);

    assert!(!speeds.is_empty(), "no link speed in {transcript}");
    assert!(
        speeds
            .iter()
            .all(|speed| (SLOWEST_LINK_KB_PER_SECOND..=FASTEST_LINK_KB_PER_SECOND).contains(speed)),
        "{speeds:?}"
    );
}

#[test]
fn the_run_ends_with_the_number_of_protocol_violations_and_there_are_none() {
    let transcript = run_first_step_then_stop();

    assert!(
        transcript.trim_end().ends_with("Protocol violations: 0"),
        "{transcript}"
    );
}

#[test]
fn a_run_stopped_at_the_first_prompt_still_ends_with_the_violation_count() {
    let mut conversation = ScriptedConversation::new(|_, _| Some("q".to_owned()));

    let (result, _) =
        capture_logs(|| start_bring_up_test(&build_simulated_options(), true, &mut conversation));

    assert!(result.is_ok());
    assert!(
        conversation
            .transcript()
            .trim_end()
            .ends_with("Protocol violations: 0")
    );
}

#[test]
fn piped_input_gets_the_notice_before_anything_else_and_the_run_still_reports() {
    let transcript = run_first_step_then_stop_with_input(false);

    assert_eq!(
        transcript.lines().next(),
        Some(PIPED_INPUT_NOTICE),
        "{transcript}"
    );
    assert_eq!(
        transcript.matches(PIPED_INPUT_NOTICE).count(),
        1,
        "{transcript}"
    );
    assert!(transcript.contains(SIMULATED_NOTICE), "{transcript}");
    assert!(
        transcript.trim_end().ends_with("Protocol violations: 0"),
        "{transcript}"
    );
}

#[test]
fn keyboard_input_gets_no_piped_input_notice() {
    let transcript = run_first_step_then_stop_with_input(true);

    assert!(!transcript.contains(PIPED_INPUT_NOTICE), "{transcript}");
}

#[test]
fn the_piped_input_notice_is_one_line_naming_powershell_and_windows_terminal() {
    assert!(!PIPED_INPUT_NOTICE.trim().is_empty());
    assert!(!PIPED_INPUT_NOTICE.contains('\n'), "{PIPED_INPUT_NOTICE}");
    assert!(
        PIPED_INPUT_NOTICE.contains("PowerShell"),
        "{PIPED_INPUT_NOTICE}"
    );
    assert!(
        PIPED_INPUT_NOTICE.contains("Windows Terminal"),
        "{PIPED_INPUT_NOTICE}"
    );
}
