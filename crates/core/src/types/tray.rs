// What the Tray icon shows and offers, as plain data, and the shapes its icons are drawn from.

use crate::types::screen::ScreenStatus;

/// What the Tray icon has to tell the user about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub screen_status: ScreenStatus,
}

/// Everything the Tray icon shows at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayView {
    pub icon: TrayIconVariant,
    pub tooltip: String,
    pub menu: Vec<TrayMenuItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconVariant {
    Normal,
    Problem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuItem {
    /// Greyed text that cannot be chosen.
    StatusLine {
        label: String,
    },
    Action {
        label: String,
        action: TrayAction,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Quit,
}

/// Where the Tray icon's menu opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPosition {
    At {
        x: i32,
        y: i32,
    },
    /// Windows did not say where: the menu opens at the mouse pointer.
    AtPointer,
}

/// One drawn icon: square, rows from top to bottom, colours as blue, green, red, alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayIconImage {
    pub size: usize,
    pub pixels: Vec<[u8; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// The rectangles both icons are made of at one size; each size is fitted to whole pixels by
/// hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayIconShape {
    pub size: usize,
    pub panel: PixelRect,
    pub corner_radius: usize,
    pub halo_width: usize,
    /// The normal icon's mark.
    pub line: PixelRect,
    /// The problem icon's mark: an exclamation mark.
    pub exclamation_bar: PixelRect,
    pub exclamation_dot: PixelRect,
}
