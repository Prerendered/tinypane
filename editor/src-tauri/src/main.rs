// Starts the editor; it runs only while its window is open and reaches the core through the Local API.
// caution: without the attribute below, release builds open a console window beside the editor.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> tauri::Result<()> {
    tinypane_editor_lib::run()
}
