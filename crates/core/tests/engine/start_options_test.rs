// Covers the arguments and variables a start understands.

use std::ffi::OsString;
use std::path::PathBuf;

use tinypane_core::constants::bring_up_test::BRING_UP_TEST_ARGUMENT;
use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
use tinypane_core::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use tinypane_core::engine::start_options::{StartOptionsError, parse_start_options};
use tinypane_core::types::start_options::{StartOptions, Subcommand};

fn no_variables(_name: &str) -> Option<OsString> {
    None
}

fn get_unknown_argument(argument: &str) -> String {
    let error = parse_start_options([OsString::from(argument)], no_variables).unwrap_err();
    let StartOptionsError::UnknownArgument { argument } = error;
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
