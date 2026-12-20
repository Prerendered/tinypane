// The words a developer controls the Simulated screen with on the command line.

use std::time::Duration;

/// Starts one action: `--at <seconds> <action> [value]`.
pub const SCREEN_ACTION_ARGUMENT: &str = "--at";

/// Saves what the Simulated screen shows; followed by a file name.
pub const PICTURE_ACTION: &str = "picture";

/// Takes the cable and the power away.
pub const UNPLUG_ACTION: &str = "unplug";

/// Plugs the Simulated screen in again; followed by the new port name.
pub const REPLUG_ACTION: &str = "replug";

/// Lets another program take the port.
pub const PORT_BUSY_ACTION: &str = "port-busy";

/// Lets that program give the port back.
pub const PORT_FREE_ACTION: &str = "port-free";

/// Sends the PC to sleep: the Core hears of it first, then the port is gone.
pub const SLEEP_ACTION: &str = "sleep";

/// Wakes the PC: the port is back first, then the Core hears of it.
pub const RESUME_ACTION: &str = "resume";

/// Ends the Core normally.
pub const STOP_ACTION: &str = "stop";

/// The only kind of file a picture may replace.
pub const PICTURE_FILE_EXTENSION: &str = "png";

/// Far longer than a Full redraw; a Core that redraws without a pause must not hold the picture
/// back forever.
pub const PICTURE_WAIT_LIMIT: Duration = Duration::from_secs(5);

/// Shown in panic log lines.
pub const SCREEN_CONTROL_THREAD_NAME: &str = "simulated-screen-control";
