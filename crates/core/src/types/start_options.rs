// What one start of the Core was told by its arguments and environment.

use std::path::PathBuf;

use crate::types::simulated_screen_control::ScheduledScreenAction;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartOptions {
    pub subcommand: Subcommand,
    /// `None` means the default folder under %LOCALAPPDATA%.
    pub data_folder_path: Option<PathBuf>,
    /// False means the real Screen. True exactly when the screen variable equals the
    /// Simulated value; nothing is trimmed and no case is folded.
    pub is_screen_simulated: bool,
    /// In the order typed; always empty with the real Screen and for the Bring-up test.
    pub simulated_screen_actions: Vec<ScheduledScreenAction>,
    /// The screen variable's text when it is set, not empty and not the Simulated value, so
    /// the real Screen is used despite it; shortened and printable. `None` otherwise.
    pub ignored_screen_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subcommand {
    RunCore,
    BringUpTest,
}
