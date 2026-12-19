// Guards the tables of the Bring-up test against gaps and unreadable text.

use std::time::Duration;

use tinypane_core::constants::bring_up_test::{
    ANSWER_HINT, ANSWER_OR_REPEAT_HINT, ANSWER_WAIT_LIMIT, ANSWER_WAIT_SLICE, BLUE_SQUARE,
    BLUE_SQUARE_QUESTION, BLUE_SQUARE_STEP, BRIGHT_PERCENT, BRIGHTNESS_QUESTION, BRIGHTNESS_STEP,
    BRING_UP_BRIGHTNESS_PERCENT, BRING_UP_STEP_COUNT, BRING_UP_TEST_ARGUMENT, BYTES_PER_KILOBYTE,
    COMING_BACK_TEXT, CUT_OFF_BYTES, CUT_OFF_QUESTION, CUT_OFF_STEP, DARK_QUESTION, DARK_STEP,
    DIM_PERCENT, FULL_SCREEN, GOING_DARK_TEXT, GREEN_BAR_HEIGHT, INTRO_TEXT, KEYBOARD_THREAD_NAME,
    LINE_WIDTH, LINES_BOX, LINES_QUESTION, LINES_STEP, LINK_SPEED_NOTE, LOOK_AGAIN_PROMPT,
    LOOK_TIME, MANUAL_CHECKS_TEXT, MAX_BROKEN_ANSWERS_IN_A_ROW, MICROSECONDS_PER_SECOND,
    NO_ANSWER_TEXT, NO_SUSPECT_ROWS_SO_FAR, PIXEL_WRITE_SIZE_FILLS, PLUG_IN_PROMPT,
    PORT_HANG_LIMIT, PORT_HANG_REASON, PORT_HELD_AFTER_HANG_TEXT, PORT_THREAD_NAME,
    POWER_ON_QUESTION, PROTOCOL_ROW_NAMES, RECONNECT_ATTEMPTS, RECONNECT_INTERVAL,
    RECOVERY_QUESTION, RED_QUESTION, RED_STEP, REPLUG_PROMPT, REPORT_FIRST_LINE, REPORT_LAST_LINE,
    RUN_TITLE, SIMULATED_NOTICE, SLEEP_QUESTION, SLEEP_STEP, UNPLUG_STEP, UNPLUG_WAIT_LIMIT,
    WRITE_SIZE_QUESTION, WRITE_SIZES_STEP,
};
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{HELLO_REPLY_TIMEOUT, SCREEN_WRITE_TIMEOUT};
use tinypane_core::types::bring_up_test::{BringUpQuestion, BringUpStep, ChoiceOutcome};
use tinypane_core::types::frame::DirtyRect;

const MAX_LINE_CHARACTERS: usize = 80;

const STEPS: [BringUpStep; 9] = [
    RED_STEP,
    BLUE_SQUARE_STEP,
    DARK_STEP,
    LINES_STEP,
    BRIGHTNESS_STEP,
    SLEEP_STEP,
    WRITE_SIZES_STEP,
    CUT_OFF_STEP,
    UNPLUG_STEP,
];

const QUESTIONS: [BringUpQuestion; 10] = [
    RED_QUESTION,
    BLUE_SQUARE_QUESTION,
    DARK_QUESTION,
    LINES_QUESTION,
    BRIGHTNESS_QUESTION,
    SLEEP_QUESTION,
    WRITE_SIZE_QUESTION,
    CUT_OFF_QUESTION,
    POWER_ON_QUESTION,
    RECOVERY_QUESTION,
];

fn all_texts() -> Vec<&'static str> {
    let mut texts = vec![
        INTRO_TEXT,
        REPLUG_PROMPT,
        PLUG_IN_PROMPT,
        MANUAL_CHECKS_TEXT,
        NO_ANSWER_TEXT,
        SIMULATED_NOTICE,
        RUN_TITLE,
        ANSWER_HINT,
        ANSWER_OR_REPEAT_HINT,
        LOOK_AGAIN_PROMPT,
        GOING_DARK_TEXT,
        COMING_BACK_TEXT,
        PORT_HANG_REASON,
        REPORT_FIRST_LINE,
        REPORT_LAST_LINE,
        PORT_HELD_AFTER_HANG_TEXT,
        LINK_SPEED_NOTE,
        NO_SUSPECT_ROWS_SO_FAR,
    ];
    for step in STEPS {
        texts.extend([step.title, step.intro, step.enter_hint]);
    }
    for question in QUESTIONS {
        texts.push(question.text);
        texts.extend(question.choices.iter().map(|choice| choice.text));
    }
    for (_, name) in PROTOCOL_ROW_NAMES {
        texts.push(name);
    }
    texts
}

#[test]
fn every_question_has_at_least_two_choices() {
    for question in QUESTIONS {
        assert!(question.choices.len() >= 2, "{}", question.text);
    }
}

#[test]
fn a_wrong_choice_names_rows_to_suspect() {
    for question in QUESTIONS {
        for choice in question.choices {
            if choice.outcome == ChoiceOutcome::Wrong {
                assert!(!choice.suspect_rows.is_empty(), "{}", choice.text);
            }
        }
    }
}

#[test]
fn an_expected_or_observed_choice_names_no_rows() {
    for question in QUESTIONS {
        for choice in question.choices {
            if matches!(
                choice.outcome,
                ChoiceOutcome::Expected | ChoiceOutcome::Observed
            ) {
                assert!(choice.suspect_rows.is_empty(), "{}", choice.text);
            }
        }
    }
}

#[test]
fn every_row_a_choice_points_to_has_a_name() {
    for question in QUESTIONS {
        for choice in question.choices {
            for row in choice.suspect_rows {
                assert!(
                    PROTOCOL_ROW_NAMES.iter().any(|(named, _)| named == row),
                    "row {row} of {:?} has no name",
                    choice.text
                );
            }
        }
    }
}

#[test]
fn protocol_row_names_are_sorted_and_without_duplicates() {
    let rows: Vec<u8> = PROTOCOL_ROW_NAMES.iter().map(|(row, _)| *row).collect();

    let mut sorted = rows.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(rows, sorted);
}

#[test]
fn the_first_choice_of_a_question_with_a_right_answer_is_the_expected_one() {
    for question in [
        RED_QUESTION,
        BLUE_SQUARE_QUESTION,
        DARK_QUESTION,
        LINES_QUESTION,
        BRIGHTNESS_QUESTION,
        WRITE_SIZE_QUESTION,
        RECOVERY_QUESTION,
    ] {
        assert_eq!(
            question.choices[0].outcome,
            ChoiceOutcome::Expected,
            "{}",
            question.text
        );
    }
}

#[test]
fn a_question_with_no_right_answer_only_notes_what_was_seen() {
    for question in [SLEEP_QUESTION, CUT_OFF_QUESTION, POWER_ON_QUESTION] {
        for choice in question.choices {
            assert_eq!(choice.outcome, ChoiceOutcome::Observed, "{}", choice.text);
        }
    }
}

#[test]
fn the_answers_to_the_straight_lines_question_are_in_the_order_of_the_numbers_typed() {
    let texts: Vec<&str> = LINES_QUESTION
        .choices
        .iter()
        .map(|choice| choice.text)
        .collect();

    assert_eq!(texts[0], "Straight up and down, green bar at the top");
    assert_eq!(texts[1], "Slanted");
    assert_eq!(LINES_QUESTION.choices[1].suspect_rows, [10]);
    assert_eq!(LINES_QUESTION.choices[1].outcome, ChoiceOutcome::Wrong);
}

#[test]
fn all_texts_are_ascii() {
    for text in all_texts() {
        assert!(text.is_ascii(), "{text:?}");
    }
}

#[test]
fn no_line_of_any_text_is_longer_than_80_characters() {
    for text in all_texts() {
        for line in text.lines() {
            assert!(
                line.chars().count() <= MAX_LINE_CHARACTERS,
                "{} characters: {line:?}",
                line.chars().count()
            );
        }
    }
}

#[test]
fn the_intro_and_the_no_answer_line_name_the_minutes_of_the_answer_limit() {
    let minutes = format!("{} minutes", ANSWER_WAIT_LIMIT.as_secs() / 60);

    assert!(INTRO_TEXT.contains(&minutes), "{INTRO_TEXT}");
    assert!(NO_ANSWER_TEXT.contains(&minutes), "{NO_ANSWER_TEXT}");
}

#[test]
fn the_intro_says_the_report_is_only_shown_in_the_window() {
    assert!(INTRO_TEXT.contains("Nothing is saved"), "{INTRO_TEXT}");
}

#[test]
fn the_step_count_is_the_number_of_steps() {
    assert_eq!(BRING_UP_STEP_COUNT, STEPS.len());
}

#[test]
fn every_step_has_its_own_title() {
    let mut titles: Vec<&str> = STEPS.iter().map(|step| step.title).collect();
    titles.sort_unstable();
    titles.dedup();

    assert_eq!(titles.len(), STEPS.len());
}

#[test]
fn the_sleep_step_does_not_invite_the_user_to_skip_it() {
    assert_eq!(SLEEP_STEP.title, "PC sleep");
    assert!(
        SLEEP_STEP
            .enter_hint
            .starts_with("Press Enter when the PC is awake")
    );
}

#[test]
fn every_other_step_starts_on_enter_and_offers_skip_and_stop() {
    for step in STEPS.iter().filter(|step| step.title != SLEEP_STEP.title) {
        assert_eq!(
            step.enter_hint,
            "Press Enter to start (s = skip, q = stop and show the report)"
        );
    }
}

#[test]
fn the_answer_limit_is_counted_in_slices_of_one_second() {
    assert_eq!(ANSWER_WAIT_LIMIT, Duration::from_secs(15 * 60));
    assert_eq!(ANSWER_WAIT_SLICE, Duration::from_secs(1));
}

#[test]
fn the_port_hang_limit_is_well_above_the_write_timeout() {
    assert_eq!(PORT_HANG_LIMIT, Duration::from_secs(5));
    assert!(PORT_HANG_LIMIT > SCREEN_WRITE_TIMEOUT * 2);
    assert!(PORT_HANG_LIMIT > HELLO_REPLY_TIMEOUT * 2);
}

#[test]
fn the_unplug_step_waits_a_minute_for_the_cable() {
    assert_eq!(UNPLUG_WAIT_LIMIT, Duration::from_secs(60));
}

#[test]
fn a_replugged_screen_gets_ten_seconds_to_show_up() {
    assert_eq!(
        RECONNECT_INTERVAL * RECONNECT_ATTEMPTS,
        Duration::from_secs(10)
    );
}

#[test]
fn four_broken_answers_in_a_row_are_the_most_a_run_takes() {
    assert_eq!(MAX_BROKEN_ANSWERS_IN_A_ROW, 4);
}

#[test]
fn the_areas_of_the_pictures_are_where_the_steps_say() {
    assert_eq!(
        FULL_SCREEN,
        DirtyRect {
            x: 0,
            y: 0,
            width: 320,
            height: 480
        }
    );
    assert_eq!(
        BLUE_SQUARE,
        DirtyRect {
            x: 10,
            y: 10,
            width: 32,
            height: 32
        }
    );
    assert_eq!(
        LINES_BOX,
        DirtyRect {
            x: 60,
            y: 140,
            width: 200,
            height: 200
        }
    );
    assert_eq!((LINE_WIDTH, GREEN_BAR_HEIGHT), (20, 40));
}

#[test]
fn the_brightness_levels_are_bright_dim_and_medium() {
    assert_eq!(BRIGHT_PERCENT, 100);
    assert_eq!(DIM_PERCENT, 10);
    assert_eq!(BRING_UP_BRIGHTNESS_PERCENT, 50);
    assert_eq!(LOOK_TIME, Duration::from_secs(3));
}

#[test]
fn the_write_size_fills_use_three_sizes_and_three_colours() {
    let sizes: Vec<usize> = PIXEL_WRITE_SIZE_FILLS
        .iter()
        .map(|fill| fill.write_bytes)
        .collect();
    let names: Vec<&str> = PIXEL_WRITE_SIZE_FILLS
        .iter()
        .map(|fill| fill.colour_name)
        .collect();

    assert_eq!(sizes, [64, 16_384, FULL_FRAME_BYTES]);
    assert_eq!(names, ["green", "blue", "white"]);
}

#[test]
fn the_cut_off_picture_ends_at_the_end_of_a_row_in_the_upper_half() {
    assert_eq!(CUT_OFF_BYTES, FULL_FRAME_BYTES / 2);
    assert_eq!(CUT_OFF_BYTES % (320 * 2), 0);
}

#[test]
fn the_fixed_words_are_the_ones_the_user_is_told() {
    assert_eq!(BRING_UP_TEST_ARGUMENT, "bring-up-test");
    assert_eq!(KEYBOARD_THREAD_NAME, "bring-up keyboard");
    assert_eq!(PORT_THREAD_NAME, "bring-up port");
    assert_eq!(BYTES_PER_KILOBYTE, 1000);
    assert_eq!(REPORT_FIRST_LINE, "===== REPORT - copy from here =====");
    assert_eq!(REPORT_LAST_LINE, "===== to here =====");
}

#[test]
fn the_constants_file_never_names_the_serial_port_crate() {
    let source = include_str!("../../src/constants/bring_up_test.rs");

    assert!(!source.contains("serialport"));
}

#[test]
fn the_intro_tells_that_keys_pressed_before_a_question_are_thrown_away() {
    assert!(
        INTRO_TEXT.lines().any(|line| line
            == "- Answer only when this window asks. Keys pressed earlier are thrown away."),
        "{INTRO_TEXT}"
    );
}

#[test]
fn the_text_after_a_hung_call_has_three_lines_that_say_what_to_do() {
    let lines: Vec<&str> = PORT_HELD_AFTER_HANG_TEXT.lines().collect();

    assert_eq!(
        lines,
        [
            "An earlier call to the port did not end, so this test may hold it itself.",
            "Unplug the Screen, wait 3 seconds, plug it in again and press Enter.",
            "If it stays like this, stop with q and run this command again.",
        ]
    );
}

#[test]
fn the_link_speed_is_counted_in_microseconds_and_labelled_with_what_it_measures() {
    assert_eq!(MICROSECONDS_PER_SECOND, 1_000_000_u128);
    assert_eq!(LINK_SPEED_NOTE, "until the port took the last write");
}

#[test]
fn the_no_suspect_rows_so_far_text_says_a_step_was_not_answered() {
    assert_eq!(
        NO_SUSPECT_ROWS_SO_FAR,
        "none so far, but not every step was answered"
    );
}
