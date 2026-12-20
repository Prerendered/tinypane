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

/// Direction marks and line separators that could reorder or break the text around a name.
pub const TRAY_NAME_DROPPED_CHARS: [char; 14] = [
    '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}',
    '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{2028}', '\u{2029}',
];

/// What Windows reserves for the tooltip in UTF-16 units, the closing zero included.
pub const TRAY_TOOLTIP_UNITS: usize = 128;

/// Red, green, blue.
pub const TRAY_ICON_FILL_NORMAL: [u8; 3] = [0xff, 0xff, 0xff];

/// The design's warning amber: red, green, blue.
pub const TRAY_ICON_FILL_PROBLEM: [u8; 3] = [0xf7, 0xb6, 0x39];

/// Keeps both icons readable on a light and on a dark taskbar; also the colour of the mark.
pub const TRAY_ICON_HALO: [u8; 3] = [0, 0, 0];

/// The window that gets the icon's clicks; it is never visible.
pub const TRAY_WINDOW_CLASS: &str = "TinyPaneTrayIcon";

/// The registered name of the message Windows Explorer sends when its taskbar is new.
pub const TASKBAR_CREATED_MESSAGE: &str = "TaskbarCreated";

/// "Show the newest Tray view"; Windows leaves 0x8000 to 0xBFFF to each program.
pub const NEW_VIEW_MESSAGE: u32 = 0x8001;

/// How Windows tells the window about a click on the icon.
pub const ICON_EVENT_MESSAGE: u32 = 0x8002;

/// "Close an open menu". It never means Quit, so another program that posts it only closes the menu.
pub const CLOSE_MENU_MESSAGE: u32 = 0x8003;

/// Tells a window's icons apart; there is one.
pub const TRAY_ICON_ID: u32 = 1;

/// The one icon format version Windows accepts.
pub const ICON_FORMAT_VERSION: u32 = 0x0003_0000;

/// Length of the header in front of an icon's pixels.
pub const ICON_HEADER_BYTES: u32 = 40;

/// An icon bitmap has one colour plane.
pub const ICON_PLANES: u16 = 1;

/// Blue, green, red and alpha, one byte each.
pub const ICON_BITS_PER_PIXEL: u16 = 32;

/// Every drawn pixel is either solid or fully transparent: no soft edges.
pub const ICON_OPAQUE_ALPHA: u8 = 255;

/// Where nothing is drawn, so the taskbar shows through.
pub const ICON_TRANSPARENT_PIXEL: [u8; 4] = [0, 0, 0, 0];

/// Windows pads each row of an icon's 1-bit mask to whole groups of this many bytes.
pub const ICON_MASK_ROW_ALIGNMENT_BYTES: usize = 4;

/// The leftmost of the eight pixels in a mask byte is its highest bit.
pub const ICON_MASK_LEFTMOST_PIXEL: u8 = 0x80;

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
