// Reads the arguments and the environment of one start.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::constants::bring_up_test::BRING_UP_TEST_ARGUMENT;
use crate::constants::data_folder::DATA_FOLDER_VARIABLE;
use crate::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use crate::constants::start_options::MAX_LOGGED_ARGUMENT_CHARACTERS;
use crate::types::start_options::{StartOptions, Subcommand};

#[derive(Debug, thiserror::Error)]
pub enum StartOptionsError {
    #[error("unknown argument \"{argument}\"")]
    UnknownArgument { argument: String },
}

/// `arguments` come without the program name. This is the only place the environment is read.
pub fn parse_start_options(
    arguments: impl IntoIterator<Item = OsString>,
    get_variable: impl Fn(&str) -> Option<OsString>,
) -> Result<StartOptions, StartOptionsError> {
    let mut arguments = arguments.into_iter();
    let subcommand = match arguments.next() {
        None => Subcommand::RunCore,
        Some(first) if first == BRING_UP_TEST_ARGUMENT => {
            if let Some(further) = arguments.next() {
                return Err(build_unknown_argument(&further));
            }
            Subcommand::BringUpTest
        }
        Some(first) => return Err(build_unknown_argument(&first)),
    };
    let data_folder_path = get_variable(DATA_FOLDER_VARIABLE)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let is_screen_simulated =
        get_variable(SCREEN_VARIABLE).is_some_and(|value| value == SIMULATED_SCREEN_VALUE);
    Ok(StartOptions {
        subcommand,
        data_folder_path,
        is_screen_simulated,
    })
}

fn build_unknown_argument(argument: &OsString) -> StartOptionsError {
    StartOptionsError::UnknownArgument {
        argument: make_printable(&argument.to_string_lossy()),
    }
}

/// The argument is echoed to a terminal and a log, so it must stay short and on one line.
fn make_printable(argument: &str) -> String {
    argument
        .chars()
        .take(MAX_LOGGED_ARGUMENT_CHARACTERS)
        .map(|character| {
            if character.is_control() {
                '?'
            } else {
                character
            }
        })
        .collect()
}
