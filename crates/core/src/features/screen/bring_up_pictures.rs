// The Test pictures, and sending them with any write size.

use crate::constants::bring_up_test::{
    BLACK, GREEN, GREEN_BAR_HEIGHT, LINE_WIDTH, LINES_BOX, WHITE,
};
use crate::features::screen::command_packet::build_command;
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::types::frame::{DirtyRect, Rgb565};
use crate::types::screen::Command;

/// Row by row, `colour` in every pixel of `dirty_rect`.
pub fn build_solid_pixels(colour: Rgb565, dirty_rect: DirtyRect) -> Vec<u8> {
    let pixel_count = usize::from(dirty_rect.width) * usize::from(dirty_rect.height);
    colour.to_bytes().repeat(pixel_count)
}

/// For `LINES_BOX`: a green bar on top, then columns of `LINE_WIDTH`, white first, then black.
pub fn build_lines_pixels() -> Vec<u8> {
    let mut pixels = Vec::new();
    for row in 0..LINES_BOX.height {
        for column in 0..LINES_BOX.width {
            let colour = if row < GREEN_BAR_HEIGHT {
                GREEN
            } else if (column / LINE_WIDTH).is_multiple_of(2) {
                WHITE
            } else {
                BLACK
            };
            pixels.extend_from_slice(&colour.to_bytes());
        }
    }
    pixels
}

/// The command in a write of its own, then `pixels` in writes of `write_bytes` (at least 1).
///
/// Sends what it is given, also too few pixels: that is how a picture is cut off.
pub fn send_pixels(
    transport: &mut dyn ScreenTransport,
    dirty_rect: DirtyRect,
    pixels: &[u8],
    write_bytes: usize,
) -> Result<(), ScreenTransportError> {
    transport.write_packet(&build_command(Command::DisplayBitmap, dirty_rect))?;
    for pixel_chunk in pixels.chunks(write_bytes.max(1)) {
        transport.write_packet(pixel_chunk)?;
    }
    Ok(())
}
