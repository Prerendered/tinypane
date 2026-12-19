// Borrows the console of the terminal the Core was started from.
#![allow(unsafe_code)]

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// Lets a windowless process print to the terminal that started it.
///
/// Only a process that prints and then exits may call this. A Core that stays attached dies
/// when that terminal closes, and after `FreeConsole` the standard handles still hold closed
/// values, which Windows hands to the next opened file, so a log line could land in it.
pub fn attach_parent_console() {
    // SAFETY: no pointers are passed; failure (no parent console, or one already) is harmless.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
