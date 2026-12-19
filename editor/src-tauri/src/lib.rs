// Builds the editor's Tauri application: one window and the commands its web side may call.

pub mod commands;
pub mod constants;
pub mod types;

/// Runs the editor until its window closes.
///
/// # Errors
///
/// Fails when the window or the webview cannot be created.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::app_info::get_app_info_command
        ])
        .run(tauri::generate_context!())
}
