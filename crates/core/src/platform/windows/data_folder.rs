// Asks Windows for the user's local application data folder.
#![allow(unsafe_code)]

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use tinypane_shared::constants::app::APP_NAME;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, KNOWN_FOLDER_FLAG};
use windows::core::{GUID, HRESULT, PWSTR};

use crate::platform::data_folder::{DataFolderError, DataFolderLocator};

// Bound here because the windows crate's wrapper drops the pointer on failure, which leaks it.
windows::core::link!("shell32.dll" "system" fn SHGetKnownFolderPath(
    folder_id: *const GUID,
    flags: KNOWN_FOLDER_FLAG,
    token: HANDLE,
    path: *mut PWSTR,
) -> HRESULT);

pub struct WindowsDataFolderLocator;

impl DataFolderLocator for WindowsDataFolderLocator {
    fn get_default_path(&self) -> Result<PathBuf, DataFolderError> {
        let mut known_folder = PWSTR::null();
        // SAFETY: the folder id and the out pointer are valid; a null token means the current user.
        let result = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_LocalAppData,
                KF_FLAG_DEFAULT,
                HANDLE::default(),
                &mut known_folder,
            )
        };
        let local_app_data_path = result.ok().map(|()| {
            // SAFETY: on success the string is valid and null-terminated until it is freed below.
            PathBuf::from(OsString::from_wide(unsafe { known_folder.as_wide() }))
        });
        // SAFETY: null, or allocated by the shell with CoTaskMemAlloc; freed once, after its last use.
        unsafe { CoTaskMemFree(Some(known_folder.0 as *const c_void)) };
        match local_app_data_path {
            Ok(path) => Ok(path.join(APP_NAME)),
            Err(error) => Err(DataFolderError::NoDefaultPath {
                source: error.into(),
            }),
        }
    }
}
