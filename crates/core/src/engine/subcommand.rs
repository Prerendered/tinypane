// Refuses administrator rights, then runs what this start was asked for.

use std::io::{self, BufReader, IsTerminal, Write};

use crate::constants::bring_up_test::ANSWER_WAIT_LIMIT;
use crate::constants::start_options::IS_WINDOWLESS_BUILD;
use crate::engine::bring_up::start_bring_up_test;
use crate::engine::core_start::{CoreError, claim_data_folder, start_core};
use crate::engine::logging::install_logging;
use crate::engine::simulated_screen_control::run_controlled_core;
use crate::features::screen::bring_up_conversation::ConsoleConversation;
use crate::features::screen::bring_up_test::BringUpTestError;
use crate::platform::{CorePlatform, attach_parent_console};
use crate::types::start_options::{StartOptions, Subcommand};

/// The rights check comes first and applies to every subcommand: nothing is created or
/// opened by a process that should not run.
pub fn run_subcommand(options: &StartOptions, platform: &CorePlatform) -> Result<(), CoreError> {
    match platform.process_rights.is_admin() {
        Ok(false) => {}
        Ok(true) => return Err(CoreError::RunsAsAdmin),
        Err(source) => return Err(CoreError::RightsUnknown { source }),
    }
    match options.subcommand {
        Subcommand::RunCore => {
            let claimed = claim_data_folder(options, platform.data_folder_locator.as_ref())?;
            install_logging(claimed.data_folder());
            run_controlled_core(
                start_core(claimed, options, platform)?,
                &options.simulated_screen_actions,
                |report| {
                    // The Core has ended and only prints, which is what the console attach is for.
                    attach_parent_console();
                    let _ = writeln!(io::stderr(), "{report}");
                },
            )
        }
        // No Data folder, Instance lock or log: the test runs without the Core.
        Subcommand::BringUpTest => {
            if IS_WINDOWLESS_BUILD {
                return Err(CoreError::BringUpTestNeedsConsole);
            }
            let is_keyboard_input = io::stdin().is_terminal();
            let mut conversation = ConsoleConversation::new(
                BufReader::new(io::stdin()),
                io::stdout(),
                ANSWER_WAIT_LIMIT,
                is_keyboard_input,
            )
            .map_err(|source| BringUpTestError::Conversation { source })?;
            start_bring_up_test(options, is_keyboard_input, &mut conversation)
        }
    }
}
