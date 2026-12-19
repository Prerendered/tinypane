// The sizes a Frame and its Tiles are measured in.

use crate::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};

/// Side of a Tile in pixels; divides 320, 480 and the 40-pixel Grid unit exactly.
pub const TILE_SIZE: u16 = 8;

/// Every Frame has this many pixel bytes, in either Orientation.
pub const FULL_FRAME_BYTES: usize =
    SCREEN_WIDTH as usize * SCREEN_HEIGHT as usize * BYTES_PER_PIXEL;
