// Names in and around the Data folder.

/// The environment variable that gives a dev instance its own Data folder.
pub const DATA_FOLDER_VARIABLE: &str = "TINYPANE_DATA_DIR";

/// Held open and locked while a Core runs.
pub const INSTANCE_LOCK_FILE_NAME: &str = "core.lock";

/// A file is written under this suffix first and then renamed, so it is never half written.
pub const TEMPORARY_FILE_SUFFIX: &str = ".tmp";

/// A file that could not be read is kept under this suffix instead of being overwritten.
pub const BROKEN_FILE_SUFFIX: &str = ".broken";
