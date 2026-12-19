// Tells the web side which build of the editor it is running in.

use tinypane_shared::constants::app::APP_NAME;

use crate::commands::command_error::CommandError;
use crate::types::app_info::AppInfo;

/// Returns the editor's name and version.
///
/// # Errors
///
/// Never fails today; it returns `Result` because every command does, so the web side
/// handles one shape.
#[tauri::command]
pub fn get_app_info_command() -> Result<AppInfo, CommandError> {
    Ok(AppInfo {
        name: APP_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}
