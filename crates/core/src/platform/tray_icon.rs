// What the Core needs from a Tray icon, whatever draws it.

use crate::constants::tray::TRAY_TOOLTIP_UNITS;
use crate::types::tray::{TrayAction, TrayView};

/// The Core's icon in the notification area. One per process.
pub trait TrayIcon: Send + Sync {
    /// Shows `view` from now on. Any thread may call it; it never waits. Only the newest view counts,
    /// and one given before `add` is kept for it.
    fn show(&self, view: TrayView);
    /// Gets ready on the calling thread, which must then run the message loop: `on_action` is called
    /// there. The icon appears with the first view. An error means it can never appear.
    fn add(&self, on_action: Box<dyn Fn(TrayAction) + Send>) -> std::io::Result<()>;
    /// Takes the icon away. Same thread as `add`; does nothing without it.
    fn remove(&self);
}

/// UTF-16, cut so the closing zero always fits, and never in the middle of a character.
pub fn build_tooltip(text: &str) -> [u16; TRAY_TOOLTIP_UNITS] {
    let mut units = [0u16; TRAY_TOOLTIP_UNITS];
    let mut used = 0;
    for character in text.chars() {
        let mut buffer = [0u16; char::MAX_LEN_UTF16];
        let encoded = character.encode_utf16(&mut buffer);
        if used + encoded.len() > TRAY_TOOLTIP_UNITS - 1 {
            break;
        }
        units[used..used + encoded.len()].copy_from_slice(encoded);
        used += encoded.len();
    }
    units
}

/// A single `&` would underline the next letter in a Windows menu.
pub fn escape_menu_label(label: &str) -> String {
    label.replace('&', "&&")
}
