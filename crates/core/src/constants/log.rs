// Where the Core's log goes and how large it may get.

/// Relative to the Data folder.
pub const LOG_FILE_PATH: &str = "logs/core.log";

/// Added to the log file's name when it is full; only one such file is kept.
pub const ROTATED_LOG_SUFFIX: &str = ".1";

/// Two files of this size are kept, so the log never takes more than 2 MB.
pub const MAX_LOG_FILE_BYTES: u64 = 1_048_576;
