// What the Core needs from a Tray icon, whatever draws it.

use crate::constants::tray::TRAY_TOOLTIP_UNITS;
use crate::types::quit::QuitReason;
use crate::types::tray::{TrayAction, TrayView};

/// The Core's icon in the notification area. One per process.
pub trait TrayIcon: Send + Sync {
    /// Shows `view` from now on. Any thread may call it; it never waits. Only the newest view counts,
    /// and one given before `add` is kept for it.
    fn show(&self, view: TrayView);
    /// Gets ready on the calling thread, which must then run the message loop: both callbacks are
    /// called there. The icon appears with the first view. An error means it can never appear.
    ///
    /// `on_quit_request`: Windows may end the process as soon as it returns, so it returns only
    /// when the Core has done what it must.
    fn add(
        &self,
        on_action: Box<dyn Fn(TrayAction) + Send>,
        on_quit_request: Box<dyn Fn(QuitReason) + Send>,
    ) -> std::io::Result<()>;
    /// Closes an open menu. Any thread may call it; it never waits; nothing happens without a
    /// window or a menu.
    fn close_menu(&self);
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

/// The newest Tray view that waits to be shown, and whether the window was told about it.
///
/// Many `put`s before the window runs cost one message, so a stream of views cannot flood the
/// window's queue.
#[derive(Default)]
pub struct PendingView {
    view: Option<TrayView>,
    is_announced: bool,
}

impl PendingView {
    /// Replaces a waiting view.
    pub fn put(&mut self, view: TrayView) {
        self.view = Some(view);
    }

    /// `true` when a view waits and the window was not told yet; it then counts as told. The
    /// caller posts exactly one message for a `true`.
    pub fn start_announcement(&mut self) -> bool {
        if self.view.is_some() && !self.is_announced {
            self.is_announced = true;
            true
        } else {
            false
        }
    }

    /// The message could not be posted.
    pub fn cancel_announcement(&mut self) {
        self.is_announced = false;
    }

    /// The window takes the view; the next `put` is announced again.
    pub fn take(&mut self) -> Option<TrayView> {
        self.is_announced = false;
        self.view.take()
    }
}
