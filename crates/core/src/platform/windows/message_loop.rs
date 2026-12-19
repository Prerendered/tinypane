// The Windows message loop the main thread of the Core blocks in.
#![allow(unsafe_code)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;

use windows::Win32::Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage,
};

/// Blocks a thread in the Windows message loop until a stopper is used.
///
/// Stopping is an event, not a posted message: a menu runs its own message loop and throws
/// away thread messages, while an event stays set.
#[derive(Debug)]
pub struct MessageLoop {
    event: Arc<OwnedHandle>,
}

#[derive(Debug, Clone)]
pub struct MessageLoopStopper {
    event: Arc<OwnedHandle>,
}

impl MessageLoop {
    pub fn new() -> io::Result<MessageLoop> {
        // SAFETY: no pointers are passed; the returned handle is owned and closed once by `OwnedHandle`.
        let handle = unsafe { CreateEventW(None, true, false, None)? };
        // SAFETY: `handle` is a valid, open handle that nothing else owns.
        let event = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        Ok(MessageLoop {
            event: Arc::new(event),
        })
    }

    pub fn stopper(&self) -> MessageLoopStopper {
        MessageLoopStopper {
            event: Arc::clone(&self.event),
        }
    }

    /// Blocks the calling thread, which must be the one that owns the windows it dispatches to.
    pub fn run(&self) -> io::Result<()> {
        let event = HANDLE(self.event.as_raw_handle());
        loop {
            // SAFETY: `event` stays open while `self` holds the Arc.
            let wait = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&[event]),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if wait == WAIT_OBJECT_0 {
                return Ok(());
            }
            if wait == WAIT_FAILED {
                return Err(io::Error::last_os_error());
            }
            if drain_messages(event) {
                return Ok(());
            }
        }
    }
}

/// True when the stop event was seen between two messages. A stream of posted messages would
/// otherwise keep the loop here for ever.
fn drain_messages(event: HANDLE) -> bool {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid out pointer; the calls only use what `PeekMessageW` wrote;
    // `event` is open while the caller holds the Arc.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
            if WaitForSingleObject(event, 0) == WAIT_OBJECT_0 {
                return true;
            }
        }
    }
    false
}

impl MessageLoopStopper {
    /// Callable from any thread, before `run`, and any number of times.
    pub fn stop(&self) {
        // SAFETY: the handle stays open while this stopper holds the Arc.
        let _ = unsafe { SetEvent(HANDLE(self.event.as_raw_handle())) };
    }
}
