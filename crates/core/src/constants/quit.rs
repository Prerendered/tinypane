// How long the Core may take to end.

use std::time::Duration;

/// Past it the process ends anyway.
///
/// Must stay below 5 s: that is when Windows ends a program without a visible window at sign-out.
pub const QUIT_DEADLINE: Duration = Duration::from_secs(3);

/// Shown in panic log lines.
pub const QUIT_DEADLINE_THREAD_NAME: &str = "quit-deadline";
