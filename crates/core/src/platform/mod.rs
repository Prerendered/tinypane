// Every OS-specific call the core makes, behind interfaces the rest of the core depends on.

pub mod data_folder;
pub mod instance_lock;
pub mod power_events;
pub mod process_exit;
pub mod process_rights;
pub mod tray_icon;
pub mod tray_icon_image;
#[cfg(windows)]
mod windows;
