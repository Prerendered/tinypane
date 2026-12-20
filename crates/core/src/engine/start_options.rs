// Reads the arguments and the environment of one start.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::constants::bring_up_test::BRING_UP_TEST_ARGUMENT;
use crate::constants::data_folder::DATA_FOLDER_VARIABLE;
use crate::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use crate::constants::simulated_screen_control::SCREEN_ACTION_ARGUMENT;
use crate::constants::start_options::MAX_LOGGED_ARGUMENT_CHARACTERS;
use crate::features::screen::simulated_screen_control::{ScreenActionError, parse_screen_action};
use crate::types::start_options::{StartOptions, Subcommand};

#[derive(Debug, thiserror::Error)]
pub enum StartOptionsError {
    #[error("unknown argument \"{argument}\"")]
    UnknownArgument { argument: String },
    #[error(transparent)]
    ScreenAction(#[from] ScreenActionError),
}

/// `arguments` come without the program name. This is the only place the environment is read.
pub fn parse_start_options(
    arguments: impl IntoIterator<Item = OsString>,
    get_variable: impl Fn(&str) -> Option<OsString>,
) -> Result<StartOptions, StartOptionsError> {
    let mut arguments = arguments.into_iter();
    let data_folder_path = get_variable(DATA_FOLDER_VARIABLE)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let screen_value = get_variable(SCREEN_VARIABLE);
    let is_screen_simulated = screen_value
        .as_ref()
        .is_some_and(|value| value == SIMULATED_SCREEN_VALUE);
    let ignored_screen_value = screen_value
        .filter(|value| !value.is_empty() && value != SIMULATED_SCREEN_VALUE)
        .map(|value| make_printable(&value.to_string_lossy()));
    let mut simulated_screen_actions = Vec::new();
    let subcommand = match arguments.next() {
        None => Subcommand::RunCore,
        Some(first) if first == BRING_UP_TEST_ARGUMENT => {
            if let Some(further) = arguments.next() {
                return Err(build_unknown_argument(&further));
            }
            Subcommand::BringUpTest
        }
        Some(first) => {
            let mut next = Some(first);
            while let Some(argument) = next {
                if argument != SCREEN_ACTION_ARGUMENT {
                    return Err(build_unknown_argument(&argument));
                }
                if !is_screen_simulated {
                    return Err(ScreenActionError::RealScreen.into());
                }
                simulated_screen_actions.push(parse_screen_action(&mut arguments)?);
                next = arguments.next();
            }
            Subcommand::RunCore
        }
    };
    Ok(StartOptions {
        subcommand,
        data_folder_path,
        is_screen_simulated,
        simulated_screen_actions,
        ignored_screen_value,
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
