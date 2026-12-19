// Asks Windows to end this process at once.
#![allow(unsafe_code)]

use tracing::error;
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use crate::platform::process_exit::ProcessExit;

/// Not `std::process::exit`: that runs the DLLs' clean-up code, which can wait for ever for a lock
/// that a stuck thread holds.
pub struct WindowsProcessExit;

impl ProcessExit for WindowsProcessExit {
    fn exit_now(&self) {
        // SAFETY: no pointers are passed; the pseudo handle of the current process is always valid.
        if let Err(error) = unsafe { TerminateProcess(GetCurrentProcess(), 0) } {
            error!(%error, "the process could not be ended");
        }
    }
}
