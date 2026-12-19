// Refuses administrator rights, then runs what this start was asked for.

use crate::engine::core_start::{CoreError, claim_data_folder, start_core};
use crate::engine::logging::install_logging;
use crate::platform::CorePlatform;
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
            start_core(claimed)?.run()
        }
    }
}
