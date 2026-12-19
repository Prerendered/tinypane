// The PC going to sleep and waking, as the Core hears about it.

use std::sync::Arc;

/// What the PC is about to do or has just done. Locking Windows is not one: the Screen stays on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    Suspending,
    Resumed,
}

/// Called on a thread of the OS. For `Suspending`, the PC may sleep as soon as it returns.
pub type PowerEventHandler = Arc<dyn Fn(PowerEvent) + Send + Sync>;
