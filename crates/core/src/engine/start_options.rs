// Reads the arguments and the environment of one start.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::constants::data_folder::DATA_FOLDER_VARIABLE;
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
    if let Some(argument) = arguments.into_iter().next() {
        return Err(StartOptionsError::UnknownArgument {
            argument: make_printable(&argument.to_string_lossy()),
        });
    }
    let data_folder_path = get_variable(DATA_FOLDER_VARIABLE)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    Ok(StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path,
    })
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
