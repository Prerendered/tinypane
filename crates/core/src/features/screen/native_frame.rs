// Turns a Frame the way the Screen is built and cuts out the pixels to send.

use crate::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::types::frame::{DirtyRect, Frame, NativeFrame};
use crate::types::layout::Orientation;

const NATIVE_ROW_BYTES: usize = SCREEN_WIDTH as usize * BYTES_PER_PIXEL;

/// Overwrites every pixel of `native_frame` with the Frame turned to the Screen's portrait.
///
/// Landscape: Frame pixel (x, y) goes to native (`SCREEN_WIDTH` − 1 − y, x).
pub fn rotate_to_native(frame: &Frame, native_frame: &mut NativeFrame) {
    match frame.orientation() {
        Orientation::Portrait => native_frame.bytes_mut().copy_from_slice(frame.bytes()),
        Orientation::Landscape => rotate_landscape(frame.bytes(), native_frame.bytes_mut()),
    }
}

fn rotate_landscape(source: &[u8], target: &mut [u8]) {
    let source_row_bytes = usize::from(SCREEN_HEIGHT) * BYTES_PER_PIXEL;
    let last_column = usize::from(SCREEN_WIDTH) - 1;
    for (native_y, row) in target
        .as_chunks_mut::<NATIVE_ROW_BYTES>()
        .0
        .iter_mut()
        .enumerate()
    {
        for (native_x, pixel) in row
            .as_chunks_mut::<BYTES_PER_PIXEL>()
            .0
            .iter_mut()
            .enumerate()
        {
            let start = (last_column - native_x) * source_row_bytes + native_y * BYTES_PER_PIXEL;
            pixel.copy_from_slice(&source[start..start + BYTES_PER_PIXEL]);
        }
    }
}

/// Replaces the contents of `pixels` with the rect's pixels, row by row.
///
/// The part of the rect outside the Screen is not copied, so `pixels` is then too short and the
/// driver refuses it.
pub fn copy_dirty_rect_pixels(
    native_frame: &NativeFrame,
    dirty_rect: DirtyRect,
    pixels: &mut Vec<u8>,
) {
    pixels.clear();
    let first_byte = usize::from(dirty_rect.x) * BYTES_PER_PIXEL;
    let end_byte = (usize::from(dirty_rect.x) + usize::from(dirty_rect.width)) * BYTES_PER_PIXEL;
    let rows = native_frame
        .bytes()
        .as_chunks::<NATIVE_ROW_BYTES>()
        .0
        .iter();
    for row in rows
        .skip(usize::from(dirty_rect.y))
        .take(usize::from(dirty_rect.height))
    {
        let end = end_byte.min(NATIVE_ROW_BYTES);
        if let Some(part) = row.get(first_byte.min(end)..end) {
            pixels.extend_from_slice(part);
        }
    }
}

/// Makes the rect in `target` equal to `source`; the part outside the Screen is ignored.
pub fn copy_dirty_rect(source: &NativeFrame, dirty_rect: DirtyRect, target: &mut NativeFrame) {
    let first_byte = usize::from(dirty_rect.x) * BYTES_PER_PIXEL;
    let end_byte = ((usize::from(dirty_rect.x) + usize::from(dirty_rect.width)) * BYTES_PER_PIXEL)
        .min(NATIVE_ROW_BYTES);
    if first_byte >= end_byte {
        return;
    }
    let source_rows = source.bytes().as_chunks::<NATIVE_ROW_BYTES>().0.iter();
    let target_rows = target
        .bytes_mut()
        .as_chunks_mut::<NATIVE_ROW_BYTES>()
        .0
        .iter_mut();
    for (source_row, target_row) in source_rows
        .zip(target_rows)
        .skip(usize::from(dirty_rect.y))
        .take(usize::from(dirty_rect.height))
    {
        target_row[first_byte..end_byte].copy_from_slice(&source_row[first_byte..end_byte]);
    }
}
