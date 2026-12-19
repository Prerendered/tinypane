// Tells the Core when the PC goes to sleep and wakes.

use crate::types::power::PowerEventHandler;

/// Dropping it ends the events.
pub trait PowerEventSubscription: Send {}

pub trait PowerEvents: Send + Sync {
    /// The handler is called on a thread of the OS, never on the caller's.
    fn subscribe(
        &self,
        handler: PowerEventHandler,
    ) -> std::io::Result<Box<dyn PowerEventSubscription>>;
}
