// The commands that make the Screen Dark.

use crate::features::screen::frame_sender::{LastSentFrame, send_frame};
use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::ScreenTransport;
use crate::types::frame::NativeFrame;
use crate::types::screen::DarkScreenMethod;

/// `BacklightOff` sends SCREEN_OFF only. `BlackFill` draws a black picture, sending only the
/// areas not known to be black; it is never interrupted.
pub fn turn_dark(
    driver: &dyn ScreenDriver,
    transport: &mut dyn ScreenTransport,
    method: DarkScreenMethod,
    last_sent: &mut LastSentFrame,
    pixels: &mut Vec<u8>,
) -> Result<(), ScreenDriverError> {
    match method {
        DarkScreenMethod::BacklightOff => driver.turn_screen_off(transport),
        DarkScreenMethod::BlackFill => {
            // Allocated for this call only.
            let black = NativeFrame::default();
            send_frame(driver, transport, last_sent, &black, pixels, || false).map(|_| ())
        }
    }
}
