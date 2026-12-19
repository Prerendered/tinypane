// How long the Core waits around a sleep of the PC.

use std::time::Duration;

/// The longest the Core holds up a sleep. Windows gives a program about 2 s; a Black fill takes
/// about 1.6 s.
pub const SLEEP_WAIT_LIMIT: Duration = Duration::from_millis(1_800);

/// Windows sends a second resume event when it notices the user.
pub const RESUME_MERGE_WINDOW: Duration = Duration::from_secs(5);

/// Windows may need seconds to bring the USB port back; a lost Screen is searched for, but not
/// reported, that long.
pub const RESUME_STATUS_GRACE: Duration = Duration::from_secs(10);

/// The unit of the Recovery redraw setting.
pub const RECOVERY_REDRAW_UNIT: Duration = Duration::from_mins(1);
