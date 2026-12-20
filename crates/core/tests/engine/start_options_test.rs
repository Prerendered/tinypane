// Covers the arguments and variables a start understands.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use tinypane_core::constants::bring_up_test::BRING_UP_TEST_ARGUMENT;
use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
use tinypane_core::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use tinypane_core::constants::start_options::MAX_LOGGED_ARGUMENT_CHARACTERS;
use tinypane_core::engine::core_start::format_exit_reason;
use tinypane_core::engine::start_options::{StartOptionsError, parse_start_options};
use tinypane_core::features::screen::simulated_screen_control::ScreenActionError;
use tinypane_core::types::simulated_screen_control::{
    ScheduledScreenAction, SimulatedScreenAction,
};
use tinypane_core::types::start_options::{StartOptions, Subcommand};

fn no_variables(_name: &str) -> Option<OsString> {
    None
}

fn get_unknown_argument(argument: &str) -> String {
    let error = parse_start_options([OsString::from(argument)], no_variables).unwrap_err();
    let StartOptionsError::UnknownArgument { argument } = error else {
        panic!("the error is not an unknown argument");
    };
    argument
}

#[test]
fn no_arguments_run_the_core_in_the_default_data_folder() {
    let options = parse_start_options(Vec::<OsString>::new(), no_variables).unwrap();

    assert_eq!(
        options,
        StartOptions {
            subcommand: Subcommand::RunCore,
            data_folder_path: None,
            is_screen_simulated: false,
            simulated_screen_actions: Vec::new(),
            ignored_screen_value: None,
        }
    );
}

#[test]
fn data_folder_variable_gives_the_data_folder_path() {
    let options = parse_start_options(Vec::<OsString>::new(), |name| {
        (name == DATA_FOLDER_VARIABLE).then(|| OsString::from("C:/somewhere/else"))
    })
    .unwrap();

    assert_eq!(
        options.data_folder_path,
        Some(PathBuf::from("C:/somewhere/else"))
    );
}

#[test]
fn only_the_data_folder_variable_gives_the_data_folder_path() {
    let options = parse_start_options(Vec::<OsString>::new(), |name| {
        (name != DATA_FOLDER_VARIABLE).then(|| OsString::from("C:/not-the-data-folder"))
    })
    .unwrap();

    assert_eq!(options.data_folder_path, None);
}

#[test]
fn unset_data_folder_variable_means_the_default_folder() {
    let options = parse_start_options(Vec::<OsString>::new(), no_variables).unwrap();

    assert_eq!(options.data_folder_path, None);
}

#[test]
fn empty_data_folder_variable_counts_as_unset() {
    let options = parse_start_options(Vec::<OsString>::new(), |_| Some(OsString::new())).unwrap();

    assert_eq!(options.data_folder_path, None);
}

#[test]
fn unknown_argument_with_a_line_break_and_1000_characters_is_one_short_line() {
    let long_argument = format!("--bad\nline{}", "x".repeat(1000));

    let error = parse_start_options([OsString::from(long_argument)], no_variables).unwrap_err();

    let reason = error.to_string();
    assert!(!reason.contains('\n') && !reason.contains('\r'));
    assert!(reason.starts_with("unknown argument \""));
    assert!(reason.chars().count() < 100);
}

#[test]
fn unknown_argument_is_cut_at_40_characters() {
    let argument = get_unknown_argument(&"y".repeat(1000));

    assert_eq!(argument, "y".repeat(40));
}

#[test]
fn unknown_argument_that_fits_is_kept_whole() {
    assert_eq!(get_unknown_argument("--bogus"), "--bogus");
}

#[test]
fn unknown_argument_has_its_control_characters_replaced() {
    let argument = get_unknown_argument("a\r\nb\tc\u{1b}[31md\u{0}e");

    assert!(argument.chars().all(|character| !character.is_control()));
    assert!(argument.starts_with('a') && argument.ends_with('e'));
}

#[test]
fn unknown_argument_is_refused_even_next_to_a_data_folder_variable() {
    let result = parse_start_options([OsString::from("--bogus")], |_| {
        Some(OsString::from("C:/somewhere"))
    });

    assert!(matches!(
        result,
        Err(StartOptionsError::UnknownArgument { .. })
    ));
}

#[test]
fn second_argument_is_not_skipped_when_the_first_is_unknown() {
    let result = parse_start_options(
        [OsString::from("--first"), OsString::from("--second")],
        no_variables,
    );

    assert!(matches!(
        result,
        Err(StartOptionsError::UnknownArgument { .. })
    ));
}

#[cfg(windows)]
#[test]
fn argument_that_is_not_valid_unicode_is_refused_without_a_panic() {
    use std::os::windows::ffi::OsStringExt;

    let lone_surrogate = OsString::from_wide(&[0x0061, 0xD800, 0x0062]);

    let result = parse_start_options([lone_surrogate], no_variables);

    let Err(StartOptionsError::UnknownArgument { argument }) = result else {
        panic!("a lone surrogate was accepted");
    };
    assert!(argument.chars().all(|character| !character.is_control()));
}

fn get_simulated_flag(value: Option<&str>) -> bool {
    let options = parse_start_options(Vec::<OsString>::new(), |name| {
        if name == SCREEN_VARIABLE {
            value.map(OsString::from)
        } else {
            None
        }
    })
    .unwrap();
    options.is_screen_simulated
}

#[test]
fn the_bring_up_test_argument_starts_the_bring_up_test() {
    let options =
        parse_start_options([OsString::from(BRING_UP_TEST_ARGUMENT)], no_variables).unwrap();

    assert_eq!(
        options,
        StartOptions {
            subcommand: Subcommand::BringUpTest,
            data_folder_path: None,
            is_screen_simulated: false,
            simulated_screen_actions: Vec::new(),
            ignored_screen_value: None,
        }
    );
}

#[test]
fn a_second_argument_after_the_bring_up_test_is_refused_by_name() {
    let result = parse_start_options(
        [
            OsString::from(BRING_UP_TEST_ARGUMENT),
            OsString::from("--extra"),
        ],
        no_variables,
    );

    let Err(StartOptionsError::UnknownArgument { argument }) = result else {
        panic!("a second argument after the Bring-up test was accepted");
    };
    assert_eq!(argument, "--extra");
}

#[test]
fn the_bring_up_test_argument_is_matched_exactly() {
    assert_eq!(get_unknown_argument("Bring-Up-Test"), "Bring-Up-Test");
    assert_eq!(get_unknown_argument("bring-up-test "), "bring-up-test ");
    assert_eq!(get_unknown_argument("--bring-up-test"), "--bring-up-test");
}

#[test]
fn the_simulated_value_of_the_screen_variable_means_the_simulated_screen() {
    assert!(get_simulated_flag(Some(SIMULATED_SCREEN_VALUE)));
}

#[test]
fn the_screen_variable_unset_or_empty_means_the_real_screen() {
    assert!(!get_simulated_flag(None));
    assert!(!get_simulated_flag(Some("")));
}

#[test]
fn any_other_value_of_the_screen_variable_means_the_real_screen() {
    for value in [
        "Simulated",
        "SIMULATED",
        " simulated",
        "simulated ",
        "simulated\n",
        "sim",
        "real",
        "1",
        "true",
    ] {
        assert!(!get_simulated_flag(Some(value)), "{value:?}");
    }
}

#[test]
fn only_the_screen_variable_gives_the_simulated_screen() {
    let options = parse_start_options(Vec::<OsString>::new(), |name| {
        (name != SCREEN_VARIABLE).then(|| OsString::from(SIMULATED_SCREEN_VALUE))
    })
    .unwrap();

    assert!(!options.is_screen_simulated);
}

#[test]
fn the_simulated_screen_is_chosen_for_the_bring_up_test_and_for_the_core_alike() {
    let get_variable = |name: &str| (name == SCREEN_VARIABLE).then(|| OsString::from("simulated"));

    let core = parse_start_options(Vec::<OsString>::new(), get_variable).unwrap();
    let bring_up =
        parse_start_options([OsString::from(BRING_UP_TEST_ARGUMENT)], get_variable).unwrap();

    assert!(core.is_screen_simulated);
    assert!(bring_up.is_screen_simulated);
    assert_eq!(bring_up.subcommand, Subcommand::BringUpTest);
}

fn get_variables_of_screen(value: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        if name == SCREEN_VARIABLE {
            value.map(OsString::from)
        } else {
            None
        }
    }
}

fn simulated_variables(name: &str) -> Option<OsString> {
    (name == SCREEN_VARIABLE).then(|| OsString::from(SIMULATED_SCREEN_VALUE))
}

fn to_arguments(arguments: &[&str]) -> Vec<OsString> {
    arguments
        .iter()
        .map(|argument| OsString::from(*argument))
        .collect()
}

#[test]
fn the_at_argument_is_refused_with_the_real_screen_in_every_case_the_variable_is_not_simulated() {
    for screen_value in [None, Some(""), Some("serial"), Some("Simulated")] {
        for arguments in [
            vec!["--at", "1", "unplug"],
            vec!["--at", "nonsense"],
            vec!["--at"],
            vec!["--at", "1", "unplug", "extra"],
        ] {
            let result = parse_start_options(
                to_arguments(&arguments),
                get_variables_of_screen(screen_value),
            );

            assert!(
                matches!(
                    result,
                    Err(StartOptionsError::ScreenAction(
                        ScreenActionError::RealScreen
                    ))
                ),
                "{screen_value:?} {arguments:?}: {result:?}"
            );
        }
    }
}

#[test]
fn the_refusal_with_the_real_screen_is_one_line_that_names_the_screen_variable() {
    let error =
        parse_start_options(to_arguments(&["--at", "1", "unplug"]), no_variables).unwrap_err();

    let reason = format_exit_reason(&error);

    assert!(!reason.contains('\n') && !reason.contains('\r'));
    assert!(reason.contains(SCREEN_VARIABLE), "{reason}");
    assert!(!reason.is_empty());
}

#[test]
fn two_at_arguments_in_a_row_give_both_actions_in_the_order_typed() {
    let options = parse_start_options(
        to_arguments(&["--at", "2", "unplug", "--at", "1.5", "replug", "SIM2"]),
        simulated_variables,
    )
    .unwrap();

    assert_eq!(
        options.simulated_screen_actions,
        vec![
            ScheduledScreenAction {
                due_after: Duration::from_secs(2),
                action: SimulatedScreenAction::Unplug,
            },
            ScheduledScreenAction {
                due_after: Duration::from_millis(1500),
                action: SimulatedScreenAction::Replug {
                    port_name: "SIM2".to_string(),
                },
            },
        ]
    );
    assert_eq!(options.subcommand, Subcommand::RunCore);
    assert!(options.is_screen_simulated);
}

#[test]
fn without_the_at_argument_the_list_of_actions_is_empty() {
    let simulated = parse_start_options(Vec::<OsString>::new(), simulated_variables).unwrap();
    let real = parse_start_options(Vec::<OsString>::new(), no_variables).unwrap();

    assert!(simulated.simulated_screen_actions.is_empty());
    assert!(real.simulated_screen_actions.is_empty());
}

#[test]
fn an_argument_after_an_action_is_an_unknown_argument_named_as_typed() {
    for extra in ["extra", BRING_UP_TEST_ARGUMENT] {
        let result = parse_start_options(
            to_arguments(&["--at", "1", "unplug", extra]),
            simulated_variables,
        );

        let Err(StartOptionsError::UnknownArgument { argument }) = result else {
            panic!("{extra}: the argument after the action was not refused");
        };
        assert_eq!(argument, extra);
    }
}

#[test]
fn the_bring_up_test_argument_followed_by_the_at_argument_is_an_unknown_argument() {
    let result = parse_start_options(
        to_arguments(&[BRING_UP_TEST_ARGUMENT, "--at", "1", "unplug"]),
        simulated_variables,
    );

    let Err(StartOptionsError::UnknownArgument { argument }) = result else {
        panic!("the at argument after the Bring-up test was accepted");
    };
    assert_eq!(argument, "--at");
}

#[test]
fn a_bad_action_on_the_simulated_screen_gives_the_error_of_the_action() {
    let result = parse_start_options(to_arguments(&["--at", "x", "unplug"]), simulated_variables);

    assert!(matches!(
        result,
        Err(StartOptionsError::ScreenAction(
            ScreenActionError::Incomplete
        ))
    ));
}

#[test]
fn an_error_of_the_action_is_one_line_when_it_leaves_the_start() {
    let error =
        parse_start_options(to_arguments(&["--at", "1", "jump"]), simulated_variables).unwrap_err();

    let reason = format_exit_reason(&error);

    assert!(!reason.contains('\n') && !reason.contains('\r'));
    assert!(reason.contains("--at"), "{reason}");
}

#[test]
fn an_argument_that_is_not_at_is_unknown_also_on_the_simulated_screen() {
    let result = parse_start_options(
        to_arguments(&["--at", "1", "unplug", "--bogus"]),
        simulated_variables,
    );

    assert!(matches!(
        result,
        Err(StartOptionsError::UnknownArgument { .. })
    ));
}

#[test]
fn the_at_argument_and_the_data_folder_variable_work_together() {
    let options = parse_start_options(to_arguments(&["--at", "0", "stop"]), |name| match name {
        SCREEN_VARIABLE => Some(OsString::from(SIMULATED_SCREEN_VALUE)),
        DATA_FOLDER_VARIABLE => Some(OsString::from("C:/somewhere/else")),
        _ => None,
    })
    .unwrap();

    assert_eq!(
        options.data_folder_path,
        Some(PathBuf::from("C:/somewhere/else"))
    );
    assert_eq!(
        options.simulated_screen_actions,
        vec![ScheduledScreenAction {
            due_after: Duration::ZERO,
            action: SimulatedScreenAction::StopCore,
        }]
    );
}

fn get_ignored_screen_value(value: Option<OsString>) -> Option<String> {
    parse_start_options(Vec::<OsString>::new(), |name| {
        if name == SCREEN_VARIABLE {
            value.clone()
        } else {
            None
        }
    })
    .unwrap()
    .ignored_screen_value
}

#[test]
fn a_screen_variable_that_is_unset_empty_or_simulated_ignores_nothing() {
    assert_eq!(get_ignored_screen_value(None), None);
    assert_eq!(get_ignored_screen_value(Some(OsString::from(""))), None);
    assert_eq!(
        get_ignored_screen_value(Some(OsString::from(SIMULATED_SCREEN_VALUE))),
        None
    );
}

#[test]
fn a_near_miss_of_the_screen_variable_is_kept_as_the_ignored_value() {
    for value in [
        "Simulated",
        "SIMULATED",
        " simulated",
        "simulated ",
        "sim",
        "real",
        "1",
    ] {
        assert_eq!(
            get_ignored_screen_value(Some(OsString::from(value))),
            Some(value.to_string()),
            "{value:?}"
        );
    }
}

#[test]
fn a_near_miss_still_means_the_real_screen() {
    let options = parse_start_options(
        Vec::<OsString>::new(),
        get_variables_of_screen(Some("Simulated")),
    )
    .unwrap();

    assert!(!options.is_screen_simulated);
    assert_eq!(options.ignored_screen_value.as_deref(), Some("Simulated"));
}

#[test]
fn an_ignored_value_is_cut_to_the_length_of_a_logged_argument() {
    let long = "x".repeat(500);

    let ignored = get_ignored_screen_value(Some(OsString::from(&long))).unwrap();

    assert_eq!(ignored, "x".repeat(MAX_LOGGED_ARGUMENT_CHARACTERS));
}

#[test]
fn an_ignored_value_holds_no_control_character() {
    let ignored =
        get_ignored_screen_value(Some(OsString::from("simulated\r\nFAKE LINE\u{1b}[2J"))).unwrap();

    assert!(ignored.chars().all(|character| !character.is_control()));
    assert!(ignored.starts_with("simulated??FAKE LINE"));
}

#[cfg(windows)]
#[test]
fn an_ignored_value_that_is_not_unicode_gives_its_lossy_text() {
    use std::os::windows::ffi::OsStringExt;

    let value = OsString::from_wide(&[0x0073, 0xD800, 0x0073]);

    let ignored = get_ignored_screen_value(Some(value)).unwrap();

    assert_eq!(ignored, "s\u{FFFD}s");
}

#[test]
fn the_at_argument_is_still_refused_for_a_near_miss() {
    let result = parse_start_options(
        to_arguments(&["--at", "1", "unplug"]),
        get_variables_of_screen(Some("simulated ")),
    );

    assert!(matches!(
        result,
        Err(StartOptionsError::ScreenAction(
            ScreenActionError::RealScreen
        ))
    ));
}
