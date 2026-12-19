// The PC going to sleep and waking, as the Core hears about it.

use std::sync::mpsc::SyncSender;

/// What the PC is about to do or has just done. Locking Windows is not one: the Screen stays on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    Suspending,
    Resumed,
}

/// One event on its way to the Redraw schedule; `handled` gets a `()` once the Screen was asked.
#[derive(Debug)]
pub struct PowerEventDelivery {
    pub event: PowerEvent,
    pub handled: SyncSender<()>,
}
