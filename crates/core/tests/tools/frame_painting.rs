// Paints areas of Frames for tests that compare pictures.

use tinypane_core::features::screen::native_frame::rotate_to_native;
use tinypane_core::types::frame::{Frame, NativeFrame, Rgb565};

/// Fills the area with one colour; the part outside the Frame is clipped.
pub fn fill_frame_area(frame: &mut Frame, x: u16, y: u16, width: u16, height: u16, colour: Rgb565) {
    for row in y..y.saturating_add(height) {
        for column in x..x.saturating_add(width) {
            frame.set_pixel(column, row, colour);
        }
    }
}

/// The Frame turned to the Screen's portrait, as the screen thread sends it.
pub fn build_native_frame(frame: &Frame) -> NativeFrame {
    let mut native_frame = NativeFrame::default();
    rotate_to_native(frame, &mut native_frame);
    native_frame
}
