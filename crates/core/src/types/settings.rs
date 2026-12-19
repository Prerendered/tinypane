// The user's choices for the Core itself.

use serde::ser::{Serialize, SerializeStruct, Serializer};

use crate::constants::settings::{DEFAULT_RECOVERY_REDRAW_MINUTES, RECOVERY_REDRAW_SETTING};

/// What the user chose in `settings.json`. Every field has a default, so a missing file is a
/// valid one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Minutes between two Recovery redraws; 0 turns them off.
    pub recovery_redraw_minutes: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            recovery_redraw_minutes: DEFAULT_RECOVERY_REDRAW_MINUTES,
        }
    }
}

// By hand, so the name in the file has one source: serde attributes take only literals.
impl Serialize for Settings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = [(RECOVERY_REDRAW_SETTING, self.recovery_redraw_minutes)];
        let mut state = serializer.serialize_struct("Settings", fields.len())?;
        for (name, value) in fields {
            state.serialize_field(name, &value)?;
        }
        state.end()
    }
}
