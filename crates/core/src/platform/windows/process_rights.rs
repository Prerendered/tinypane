// Asks Windows whether this process runs as administrator.
#![allow(unsafe_code)]

use std::io;

use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, PSID, WinBuiltinAdministratorsSid,
};
use windows::core::BOOL;

use crate::platform::process_rights::ProcessRights;

pub struct WindowsProcessRights;

impl ProcessRights for WindowsProcessRights {
    /// True when Administrators is enabled in the token: elevated, or UAC off. An admin user's
    /// normal, filtered token gives false.
    fn is_admin(&self) -> io::Result<bool> {
        // 72 bytes, 8-aligned: above the largest SID Windows builds (68 bytes).
        let mut sid_buffer = [0u64; 9];
        let sid = PSID(sid_buffer.as_mut_ptr().cast());
        let mut sid_size = std::mem::size_of_val(&sid_buffer) as u32;
        // SAFETY: `sid` points to a writable buffer of `sid_size` bytes that outlives both calls.
        unsafe {
            CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(sid), &mut sid_size)?;
        }
        let mut is_member = BOOL(0);
        // SAFETY: `sid` holds the valid SID written above; `is_member` is a valid out pointer.
        unsafe {
            CheckTokenMembership(None, sid, &mut is_member)?;
        }
        Ok(is_member.as_bool())
    }
}
