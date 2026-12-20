// The settings file, its setting names and their defaults.

/// Relative to the Data folder.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// Far above any real file; a huge one is not read into memory.
pub const MAX_SETTINGS_BYTES: usize = 65_536;

/// Plenty to find a typo; more would let one bad file push everything else out of the log.
pub const MAX_LOGGED_SETTING_PROBLEMS: usize = 10;

/// A name from the file is cut to this many characters in the log; a file may hold a huge one.
pub const MAX_LOGGED_SETTING_NAME_CHARS: usize = 64;

/// The setting's name in the file: minutes between two Recovery redraws, 0 for off.
pub const RECOVERY_REDRAW_SETTING: &str = "recoveryRedrawMinutes";

/// Repairs a picture that went wrong unnoticed; costs 1.4 s of sending.
pub const DEFAULT_RECOVERY_REDRAW_MINUTES: u32 = 60;

/// One day; whoever wants less often turns it off with 0.
pub const MAX_RECOVERY_REDRAW_MINUTES: u32 = 1_440;
