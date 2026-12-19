// Asks Windows for the user's local application data folder.
#![allow(unsafe_code)]

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use tinypane_shared::constants::app::APP_NAME;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

use crate::platform::data_folder::{DataFolderError, DataFolderLocator};

pub struct WindowsDataFolderLocator;

impl DataFolderLocator for WindowsDataFolderLocator {
    fn get_default_path(&self) -> Result<PathBuf, DataFolderError> {
        // SAFETY: the folder id is a valid static; no token is passed, so the current user's is used.
        let known_folder =
            unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None) }
                .map_err(|error| DataFolderError::NoDefaultPath {
                    source: error.into(),
                })?;
        // SAFETY: on success the string is valid and null-terminated until it is freed below.
        let path = PathBuf::from(OsString::from_wide(unsafe { known_folder.as_wide() }));
        // SAFETY: the shell allocated the string with CoTaskMemAlloc, and it is freed once, after its last use.
        unsafe { CoTaskMemFree(Some(known_folder.0 as *const c_void)) };
        Ok(path.join(APP_NAME))
    }
}
