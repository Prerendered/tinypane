// How long the Core waits around a sleep of the PC.

use std::time::Duration;

/// Windows gives a program about 2 s before it sleeps; a Black fill takes about 1.6 s.
pub const SLEEP_WAIT_LIMIT: Duration = Duration::from_millis(1_800);

/// Windows sends a second resume event when it notices the user.
pub const RESUME_MERGE_WINDOW: Duration = Duration::from_secs(5);

/// A wake brings two or three events.
pub const POWER_EVENT_QUEUE_CAPACITY: usize = 8;
