// Limits where this process looks for DLLs.
#![allow(unsafe_code)]

use std::io;

use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

/// Later loads find DLLs in the system folder only, never beside the exe or in the current folder.
pub fn restrict_dll_search() -> io::Result<()> {
    // SAFETY: a plain flag is passed and no pointer; the call only changes this process's search order.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.map_err(io::Error::from)
}
