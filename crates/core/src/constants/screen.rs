// Every number the Screen's protocol is made of, and the limits the code around it keeps to.

use std::time::Duration;

use crate::types::screen::DarkScreenMethod;

/// Pixels per row in the Screen's native portrait.
pub const SCREEN_WIDTH: u16 = 320;

/// Pixel rows in the Screen's native portrait.
pub const SCREEN_HEIGHT: u16 = 480;

/// A pixel is RGB565: 16 bits.
pub const BYTES_PER_PIXEL: usize = 2;

/// UNCONFIRMED: the USB vendor id the Screen reports (`docs/screen-protocol.md`, row 1).
pub const SCREEN_VENDOR_ID: u16 = 0x1A86;

/// UNCONFIRMED: the USB product id the Screen reports (`docs/screen-protocol.md`, row 1).
pub const SCREEN_PRODUCT_ID: u16 = 0x5722;

/// UNCONFIRMED: the Screen ignores the baud rate, so any safe value does
/// (`docs/screen-protocol.md`, row 2).
pub const SCREEN_BAUD_RATE: u32 = 115_200;

/// UNCONFIRMED: every Command is exactly this long (`docs/screen-protocol.md`, row 3).
pub const COMMAND_PACKET_BYTES: usize = 6;

/// UNCONFIRMED: the code that asks the Screen to identify itself
/// (`docs/screen-protocol.md`, row 5).
pub const HELLO_CODE: u8 = 69;

/// UNCONFIRMED: the code that switches the backlight off (`docs/screen-protocol.md`, row 7).
pub const SCREEN_OFF_CODE: u8 = 108;

/// UNCONFIRMED: the code that switches the backlight on (`docs/screen-protocol.md`, row 7).
pub const SCREEN_ON_CODE: u8 = 109;

/// UNCONFIRMED: the code that sets the Brightness level (`docs/screen-protocol.md`, row 6).
pub const SET_BRIGHTNESS_CODE: u8 = 110;

/// UNCONFIRMED: the code that announces the pixels of one area
/// (`docs/screen-protocol.md`, row 9).
pub const DISPLAY_BITMAP_CODE: u8 = 197;

/// UNCONFIRMED: what the Screen answers to HELLO; some Screens never answer
/// (`docs/screen-protocol.md`, row 5).
pub const HELLO_REPLY: [u8; COMMAND_PACKET_BYTES] = [0x01; COMMAND_PACKET_BYTES];

/// UNCONFIRMED: how long the answer to HELLO may take; `docs/screen-protocol.md` gives no value.
///
/// Short, because a Screen that never answers delays every connect by this much.
pub const HELLO_REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// UNCONFIRMED: the darkest Brightness level; level 0 is the brightest
/// (`docs/screen-protocol.md`, row 6).
pub const DARKEST_BRIGHTNESS_LEVEL: u8 = 255;

/// UNCONFIRMED: the end corner of an area is its last pixel, so end = start + size − this
/// (`docs/screen-protocol.md`, row 10). It becomes 0 if the corner proves exclusive.
pub const END_CORNER_OFFSET: u16 = 1;

/// UNCONFIRMED: pixel bytes may be split across writes of any size
/// (`docs/screen-protocol.md`, row 16).
///
/// Even, so a pixel is never split; about 19 ms per write at 220 KB/s, so a hung write is
/// noticed soon.
pub const PIXEL_CHUNK_BYTES: usize = 4096;

/// UNCONFIRMED: how fast the link carries pixels (`docs/screen-protocol.md`, row 13).
///
/// The Simulated screen's slow link keeps to it.
pub const LINK_BYTES_PER_SECOND: u32 = 220_000;

/// A full Frame in one write takes about 1.4 s at the UNCONFIRMED 220 KB/s, so a shorter limit
/// would cut off a healthy Screen. It must also stay under the 3 s that Quit may take.
pub const SCREEN_WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// How long stopping waits for the screen thread.
///
/// Longer than `SCREEN_WRITE_TIMEOUT`, so a write that fails in time still closes the port;
/// shorter than the 3 s that Quit may take.
pub const SCREEN_STOP_LIMIT: Duration = Duration::from_millis(2_500);

/// The Windows error for opening a port another program holds.
pub const ACCESS_DENIED_OS_CODE: i32 = 5;

/// Not a COM name, so a log never looks like the real Screen.
pub const SIMULATED_PORT_NAME: &str = "SIM1";

/// Fills the picture with white at power-on, so a pixel that was never sent stands out against
/// TinyPane's dark pictures.
pub const SIMULATED_POWER_ON_BYTE: u8 = 0xFF;

/// A gap longer than this counts as an idle link; a shorter one is timer overshoot, made up for
/// by the next write.
pub const SIMULATED_LINK_IDLE_RESET: Duration = Duration::from_millis(50);

/// The environment variable that chooses the Simulated screen for a dev instance and for tests.
pub const SCREEN_VARIABLE: &str = "TINYPANE_SCREEN";

/// The only value of `SCREEN_VARIABLE` with a meaning; anything else means the real Screen.
pub const SIMULATED_SCREEN_VALUE: &str = "simulated";

/// Shown in panic log lines.
pub const SCREEN_THREAD_NAME: &str = "screen";

/// A larger Dirty rect is sent as several, so the screen thread can act on a request between two
/// commands: about 150 ms at 220 KB/s. Costs 6 bytes per extra command.
pub const MAX_DIRTY_RECT_BYTES: usize = 32_768;

/// Used until the user sets a Brightness; half, so a first start in a dark room does not glare.
pub const DEFAULT_BRIGHTNESS_PERCENT: u8 = 50;

/// Windows needs a moment to list a Screen that was just plugged in.
pub const SCREEN_SEARCH_FIRST_DELAY: Duration = Duration::from_secs(2);

/// Retries go on for hours without a Screen.
///
/// Not 30 s: the picture must be back within 30 s of a replug, and HELLO plus a Full redraw take
/// up to 2 s.
pub const SCREEN_SEARCH_MAX_DELAY: Duration = Duration::from_secs(25);

/// A picture that does not change writes nothing, so an unplug would go unnoticed without this
/// check.
pub const SCREEN_CHECK_INTERVAL: Duration = Duration::from_secs(5);

/// The shortest read the transport allows; the answer is the error, not the bytes.
pub const SCREEN_CHECK_TIMEOUT: Duration = Duration::from_millis(1);

/// How the Screen is made Dark before sleep and at Quit.
///
/// UNCONFIRMED that SCREEN_OFF works (`docs/screen-protocol.md`, row 7); change to `BlackFill` if
/// the Bring-up test shows it does not.
pub const DARK_SCREEN_METHOD: DarkScreenMethod = DarkScreenMethod::BacklightOff;
