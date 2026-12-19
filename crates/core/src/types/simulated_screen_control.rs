// What a developer can make happen to the Simulated screen, and when.

use std::path::PathBuf;
use std::time::Duration;

/// Something a developer makes happen to the Simulated screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimulatedScreenAction {
    SavePicture {
        path: PathBuf,
    },
    Unplug,
    Replug {
        port_name: String,
    },
    /// The Core only notices at its next connect, so on a running Core after an unplug.
    OccupyPort,
    FreePort,
    Sleep,
    Resume,
    StopCore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledScreenAction {
    /// Counted from the moment the Core runs.
    pub due_after: Duration,
    pub action: SimulatedScreenAction,
}
