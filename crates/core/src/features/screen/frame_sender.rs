// Sends what changed since the last Frame, in pieces small enough to be interrupted.

use crate::constants::frame::TILE_SIZE;
use crate::constants::screen::{BYTES_PER_PIXEL, MAX_DIRTY_RECT_BYTES};
use crate::features::screen::native_frame::{copy_dirty_rect, copy_dirty_rect_pixels};
use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::ScreenTransport;
use crate::features::screen::tile_differ::calculate_dirty_rects;
use crate::types::frame::{DirtyRect, NativeFrame};
use crate::types::screen::FrameSendOutcome;

/// What the Screen shows, as far as the Core knows.
#[derive(Default)]
pub struct LastSentFrame {
    native_frame: NativeFrame,
    is_known: bool,
}

impl LastSentFrame {
    /// Nothing is known.
    pub fn new() -> LastSentFrame {
        LastSentFrame::default()
    }

    /// The next `send_frame` is a Full redraw.
    pub fn forget(&mut self) {
        self.is_known = false;
    }

    pub fn known(&self) -> Option<&NativeFrame> {
        self.is_known.then_some(&self.native_frame)
    }
}

/// Cuts a Dirty rect into pieces of at most `MAX_DIRTY_RECT_BYTES`, top to bottom; the rows of a
/// piece are a multiple of `TILE_SIZE`. Allocates no heap memory.
pub fn split_dirty_rect(dirty_rect: DirtyRect) -> impl Iterator<Item = DirtyRect> + use<> {
    let row_bytes = usize::from(dirty_rect.width) * BYTES_PER_PIXEL;
    let tile_rows = usize::from(TILE_SIZE);
    let rows_per_piece = MAX_DIRTY_RECT_BYTES
        .checked_div(row_bytes)
        .map_or(0, |rows| (rows / tile_rows * tile_rows).max(tile_rows));
    let rows_per_piece = u16::try_from(rows_per_piece).unwrap_or(u16::MAX);
    let mut next_y = dirty_rect.y;
    let mut rows_left = if dirty_rect.width == 0 {
        0
    } else {
        dirty_rect.height
    };
    std::iter::from_fn(move || {
        if rows_left == 0 {
            return None;
        }
        let height = rows_left.min(rows_per_piece);
        let piece = DirtyRect {
            x: dirty_rect.x,
            y: next_y,
            width: dirty_rect.width,
            height,
        };
        next_y = next_y.saturating_add(height);
        rows_left -= height;
        Some(piece)
    })
}

/// Sends what differs between `last_sent` and `newest`, piece by piece; a failure forgets
/// `last_sent`, as the Screen may be mid-command.
///
/// `is_interrupted` is asked before every piece but the first, so a pass always makes progress.
pub fn send_frame(
    driver: &dyn ScreenDriver,
    transport: &mut dyn ScreenTransport,
    last_sent: &mut LastSentFrame,
    newest: &NativeFrame,
    pixels: &mut Vec<u8>,
    mut is_interrupted: impl FnMut() -> bool,
) -> Result<FrameSendOutcome, ScreenDriverError> {
    let result = send_pieces(
        driver,
        transport,
        last_sent,
        newest,
        pixels,
        &mut is_interrupted,
    );
    if result.is_err() {
        last_sent.forget();
    }
    result
}

fn send_pieces(
    driver: &dyn ScreenDriver,
    transport: &mut dyn ScreenTransport,
    last_sent: &mut LastSentFrame,
    newest: &NativeFrame,
    pixels: &mut Vec<u8>,
    is_interrupted: &mut impl FnMut() -> bool,
) -> Result<FrameSendOutcome, ScreenDriverError> {
    let is_full_redraw = last_sent.known().is_none();
    let mut is_first_piece = true;
    for dirty_rect in calculate_dirty_rects(last_sent.known(), newest) {
        for piece in split_dirty_rect(dirty_rect) {
            if !is_first_piece && is_interrupted() {
                return Ok(FrameSendOutcome::Interrupted);
            }
            is_first_piece = false;
            copy_dirty_rect_pixels(newest, piece, pixels);
            driver.draw_dirty_rect(transport, piece, pixels)?;
            copy_dirty_rect(newest, piece, &mut last_sent.native_frame);
        }
    }
    if is_full_redraw {
        last_sent.is_known = true;
    }
    Ok(FrameSendOutcome::Finished)
}
