// Loads and saves the Settings; a bad file never stops the Core.

use std::fmt;

use serde_json::{Map, Value};
use tokio::sync::oneshot;
use tracing::{info, warn};

use crate::constants::settings::{
    MAX_LOGGED_SETTING_PROBLEMS, MAX_SETTINGS_BYTES, SETTINGS_FILE_NAME,
};
use crate::platform::data_folder::{DataFolder, DataFolderError};
use crate::types::engine::{EngineHandle, EngineMessage, EngineStopped};
use crate::types::settings::Settings;

/// One setting that was refused; the rest of the file still counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingProblem {
    Unknown { name: String },
}

impl fmt::Display for SettingProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Debug form: the name comes from a file, and a line break must not forge a log line.
            SettingProblem::Unknown { name } => write!(formatter, "unknown setting {name:?}"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("the settings file is not a JSON object")]
    NotAnObject { source: serde_json::Error },
}

/// Never fails: whatever is wrong with the file, the Core starts with defaults.
///
/// Only bad content sets the file aside. A file that could not be read may be fine, for
/// example while an editor or a virus scanner holds it open, so it stays for the next start.
pub fn load_settings(data_folder: &DataFolder) -> Settings {
    let bytes = match data_folder.read_file(SETTINGS_FILE_NAME, MAX_SETTINGS_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            info!("there is no settings file; using the defaults");
            return Settings::default();
        }
        Err(error @ DataFolderError::TooLarge { .. }) => {
            return set_broken_file_aside(data_folder, &error.to_string());
        }
        Err(error) => {
            warn!(
                reason = ?error,
                "the settings file could not be read; left in place, using the defaults"
            );
            return Settings::default();
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|error| error.to_string())
        .and_then(|text| parse_settings(&text).map_err(|error| error.to_string()));
    match parsed {
        Ok((settings, problems)) => {
            log_setting_problems(&problems);
            settings
        }
        Err(reason) => set_broken_file_aside(data_folder, &reason),
    }
}

fn log_setting_problems(problems: &[SettingProblem]) {
    for problem in problems.iter().take(MAX_LOGGED_SETTING_PROBLEMS) {
        warn!(problem = %problem, "a setting was refused");
    }
    let unlogged_count = problems.len().saturating_sub(MAX_LOGGED_SETTING_PROBLEMS);
    if unlogged_count > 0 {
        warn!(count = unlogged_count, "more settings were refused");
    }
}

fn set_broken_file_aside(data_folder: &DataFolder, reason: &str) -> Settings {
    match data_folder.rename_broken_file(SETTINGS_FILE_NAME) {
        Ok(broken_path) => warn!(
            reason = ?reason,
            broken_path = ?broken_path,
            "the settings file could not be used; kept under a new name, using the defaults"
        ),
        Err(error) => warn!(
            reason = ?reason,
            rename_error = ?error.to_string(),
            "the settings file could not be used and could not be renamed; using the defaults"
        ),
    }
    Settings::default()
}

/// A bad or unknown single setting never costs the user the others.
pub fn parse_settings(text: &str) -> Result<(Settings, Vec<SettingProblem>), SettingsError> {
    // PowerShell 5 writes a byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let remaining: Map<String, Value> =
        serde_json::from_str(text).map_err(|source| SettingsError::NotAnObject { source })?;
    let settings = Settings::default();
    let problems = remaining
        .into_iter()
        .map(|(name, _)| SettingProblem::Unknown { name })
        .collect();
    Ok((settings, problems))
}

pub fn save_settings(data_folder: &DataFolder, settings: &Settings) -> Result<(), DataFolderError> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(|error| DataFolderError::Io {
        path: data_folder.path().join(SETTINGS_FILE_NAME),
        source: error.into(),
    })?;
    data_folder.write_file(SETTINGS_FILE_NAME, &bytes)
}

impl EngineHandle {
    pub async fn get_settings(&self) -> Result<Settings, EngineStopped> {
        let (reply, answer) = oneshot::channel();
        self.send(EngineMessage::GetSettings { reply }).await?;
        answer.await.map_err(|_| EngineStopped)
    }
}
