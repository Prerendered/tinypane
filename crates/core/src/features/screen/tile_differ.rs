// Finds the parts of a Frame that changed, so only those are sent.

use std::iter;

use crate::constants::frame::TILE_SIZE;
use crate::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::types::frame::{DirtyRect, NativeFrame};

const TILE_COLUMNS: usize = (SCREEN_WIDTH / TILE_SIZE) as usize;
const TILE_ROWS: usize = (SCREEN_HEIGHT / TILE_SIZE) as usize;
const TILE_BYTES: usize = TILE_SIZE as usize * BYTES_PER_PIXEL;
const ROW_BYTES: usize = SCREEN_WIDTH as usize * BYTES_PER_PIXEL;

// One bit per Tile column in a `u64`.
const _: () = assert!(TILE_COLUMNS <= u64::BITS as usize);

/// A bit per Tile, one `u64` per Tile row; set means changed.
type ChangedTiles = [u64; TILE_ROWS];

/// The Dirty rects to send: changed Tiles only, on Tile borders, never overlapping, ordered by
/// top edge then left edge. `None` (nothing known to be on the Screen) gives one rect of the
/// whole Screen. Allocates no heap memory, and the result borrows neither frame.
pub fn calculate_dirty_rects(
    last_sent: Option<&NativeFrame>,
    newest: &NativeFrame,
) -> impl Iterator<Item = DirtyRect> + use<> {
    let mut changed = match last_sent {
        Some(last_sent) => find_changed_tiles(last_sent, newest),
        None => [all_columns(); TILE_ROWS],
    };
    let mut row = 0;
    iter::from_fn(move || take_next_rect(&mut changed, &mut row))
}

fn all_columns() -> u64 {
    (1u64 << TILE_COLUMNS) - 1
}

fn find_changed_tiles(last_sent: &NativeFrame, newest: &NativeFrame) -> ChangedTiles {
    let mut changed = [0u64; TILE_ROWS];
    let rows = last_sent
        .bytes()
        .as_chunks::<ROW_BYTES>()
        .0
        .iter()
        .zip(newest.bytes().as_chunks::<ROW_BYTES>().0);
    for (pixel_row, (old_row, new_row)) in rows.enumerate() {
        let tiles = old_row
            .as_chunks::<TILE_BYTES>()
            .0
            .iter()
            .zip(new_row.as_chunks::<TILE_BYTES>().0);
        for (column, (old_tile, new_tile)) in tiles.enumerate() {
            if old_tile != new_tile {
                changed[pixel_row / usize::from(TILE_SIZE)] |= 1 << column;
            }
        }
    }
    changed
}

/// Takes the topmost, then leftmost changed Tile, widens right, extends down while the whole run
/// is changed in the next row; clears what it took. `row` is the first row that may have bits.
fn take_next_rect(changed: &mut ChangedTiles, row: &mut usize) -> Option<DirtyRect> {
    while *row < TILE_ROWS && changed[*row] == 0 {
        *row += 1;
    }
    let first_row = *row;
    let bits = *changed.get(first_row)?;
    let column = bits.trailing_zeros();
    let run = (bits >> column).trailing_ones();
    let mask = ((1u64 << run) - 1) << column;
    changed[first_row] &= !mask;
    let mut end_row = first_row + 1;
    while end_row < TILE_ROWS && changed[end_row] & mask == mask {
        changed[end_row] &= !mask;
        end_row += 1;
    }
    Some(DirtyRect {
        x: to_pixels(column as usize),
        y: to_pixels(first_row),
        width: to_pixels(run as usize),
        height: to_pixels(end_row - first_row),
    })
}

fn to_pixels(tiles: usize) -> u16 {
    // At most 60 tiles of 8 pixels, so it always fits.
    u16::try_from(tiles).map_or(u16::MAX, |tiles| tiles * TILE_SIZE)
}
