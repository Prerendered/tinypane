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

// `self::`: the module has the same name as the crate.
#[cfg(windows)]
pub use self::windows::{
    dll_search::restrict_dll_search,
    message_loop::{MessageLoop, MessageLoopStopper},
    parent_console::attach_parent_console,
    plug_watch::{PlugWatch, parse_plug_event},
    power_events::{WindowsPowerEvents, parse_power_event},
    process_exit::WindowsProcessExit,
    tray_icon::{parse_icon_event, parse_quit_request},
};

use std::sync::Arc;

use self::data_folder::DataFolderLocator;
use self::power_events::PowerEvents;
use self::process_exit::ProcessExit;
use self::process_rights::ProcessRights;
use self::tray_icon::TrayIcon;

/// The OS services the core uses, built once on the main thread; tests pass fakes.
pub struct CorePlatform {
    pub process_rights: Box<dyn ProcessRights>,
    pub data_folder_locator: Box<dyn DataFolderLocator>,
    pub power_events: Box<dyn PowerEvents>,
    /// Shared: the Engine thread and the main thread both use it.
    pub tray_icon: Arc<dyn TrayIcon>,
    /// Shared: the deadline thread of a Quit uses it too.
    pub process_exit: Arc<dyn ProcessExit>,
}

#[cfg(windows)]
pub fn build_platform() -> CorePlatform {
    CorePlatform {
        process_rights: Box::new(self::windows::process_rights::WindowsProcessRights),
        data_folder_locator: Box::new(self::windows::data_folder::WindowsDataFolderLocator),
        power_events: Box::new(WindowsPowerEvents),
        tray_icon: Arc::new(self::windows::tray_icon::WindowsTrayIcon::new()),
        process_exit: Arc::new(WindowsProcessExit),
    }
}

/// Nothing to restrict outside Windows.
#[cfg(not(windows))]
pub fn restrict_dll_search() -> std::io::Result<()> {
    Ok(())
}
