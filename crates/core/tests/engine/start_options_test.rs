// Covers the arguments and variables a start understands.

use std::ffi::OsString;
use std::path::PathBuf;

use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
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
fn only_the_data_folder_variable_is_read() {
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
