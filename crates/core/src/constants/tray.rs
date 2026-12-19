// What the Tray icon says and how its two icons are drawn.

use crate::types::tray::{PixelRect, TrayIconShape};

/// Starts every tooltip and status line.
pub const STATUS_PREFIX: &str = "TinyPane — ";

/// The Screen is connected.
pub const STATUS_RUNNING: &str = "running";

/// No Screen answers.
pub const STATUS_SEARCHING: &str = "searching for the screen";

/// The Core draws on the Simulated screen.
pub const STATUS_SIMULATED: &str = "running on a simulated screen";

/// Follows the port name.
pub const STATUS_PORT_BUSY_SUFFIX: &str = " is in use by another program";

/// The menu entry that ends the Core.
pub const QUIT_LABEL: &str = "Quit TinyPane";

/// A longer name would make the menu too wide.
pub const MAX_TRAY_NAME_CHARS: usize = 40;

/// What Windows reserves for the tooltip in UTF-16 units, the closing zero included.
pub const TRAY_TOOLTIP_UNITS: usize = 128;

/// Red, green, blue.
pub const TRAY_ICON_FILL_NORMAL: [u8; 3] = [0xff, 0xff, 0xff];

/// The design's warning amber: red, green, blue.
pub const TRAY_ICON_FILL_PROBLEM: [u8; 3] = [0xf7, 0xb6, 0x39];

/// Keeps both icons readable on a light and on a dark taskbar; also the colour of the mark.
pub const TRAY_ICON_HALO: [u8; 3] = [0, 0, 0];

/// Smallest first; Windows asks for these sizes at 100, 125, 150 and 200 % scaling.
pub const TRAY_ICON_SHAPES: [TrayIconShape; 4] = [
    TrayIconShape {
        size: 16,
        panel: build_pixel_rect(3, 1, 10, 14),
        corner_radius: 2,
        halo_width: 1,
        line: build_pixel_rect(5, 7, 6, 2),
        exclamation_bar: build_pixel_rect(7, 3, 2, 6),
        exclamation_dot: build_pixel_rect(7, 11, 2, 2),
    },
    TrayIconShape {
        size: 20,
        panel: build_pixel_rect(4, 1, 12, 18),
        corner_radius: 2,
        halo_width: 1,
        line: build_pixel_rect(6, 9, 8, 2),
        exclamation_bar: build_pixel_rect(9, 4, 2, 8),
        exclamation_dot: build_pixel_rect(9, 14, 2, 2),
    },
    TrayIconShape {
        size: 24,
        panel: build_pixel_rect(4, 1, 16, 22),
        corner_radius: 3,
        halo_width: 1,
        line: build_pixel_rect(7, 10, 10, 4),
        exclamation_bar: build_pixel_rect(10, 4, 4, 10),
        exclamation_dot: build_pixel_rect(10, 16, 4, 4),
    },
    TrayIconShape {
        size: 32,
        panel: build_pixel_rect(6, 2, 20, 28),
        corner_radius: 4,
        halo_width: 2,
        line: build_pixel_rect(10, 14, 12, 4),
        exclamation_bar: build_pixel_rect(14, 6, 4, 12),
        exclamation_dot: build_pixel_rect(14, 22, 4, 4),
    },
];

const fn build_pixel_rect(x: usize, y: usize, width: usize, height: usize) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}
