// What the start Frame looks like: its colours, its edge line and the mark in each corner.

use crate::types::frame::Rgb565;

/// Near-black, the background every Component is drawn on.
pub const START_FRAME_BACKGROUND: Rgb565 = Rgb565::from_rgb(0x08, 0x0C, 0x10);

/// Light enough to see a missing side, darker than the marks.
pub const START_FRAME_EDGE_COLOUR: Rgb565 = Rgb565::from_rgb(0x63, 0x71, 0x7B);

/// A line on the outermost pixels: a cut-off edge shows as a missing line.
pub const START_FRAME_EDGE_WIDTH: u16 = 1;

/// Gap between a mark and the two edges of its corner, so the edge line stays visible.
pub const START_FRAME_MARK_INSET: u16 = 8;

/// One cell of a mark is one Tile.
pub const START_FRAME_MARK_CELL_SIZE: u16 = 8;

/// A mark is 5 × 5 cells, so 40 × 40 pixels.
pub const START_FRAME_MARK_CELLS: usize = 5;

/// The foreground colour; each mark has its own, so a wrong colour order shows.
pub const TOP_LEFT_MARK_COLOUR: Rgb565 = Rgb565::from_rgb(0xE7, 0xEB, 0xEF);

/// A solid square. In every mark the rows go top to bottom and bit 4 is the leftmost cell.
pub const TOP_LEFT_MARK_ROWS: [u8; START_FRAME_MARK_CELLS] = [0b11111; START_FRAME_MARK_CELLS];

/// The accent colour.
pub const TOP_RIGHT_MARK_COLOUR: Rgb565 = Rgb565::from_rgb(0x29, 0xD3, 0xBD);

/// A ring.
pub const TOP_RIGHT_MARK_ROWS: [u8; START_FRAME_MARK_CELLS] =
    [0b11111, 0b10001, 0b10001, 0b10001, 0b11111];

/// The warning colour.
pub const BOTTOM_LEFT_MARK_COLOUR: Rgb565 = Rgb565::from_rgb(0xF7, 0xB6, 0x39);

/// A plus.
pub const BOTTOM_LEFT_MARK_ROWS: [u8; START_FRAME_MARK_CELLS] =
    [0b00100, 0b00100, 0b11111, 0b00100, 0b00100];

/// The error colour.
pub const BOTTOM_RIGHT_MARK_COLOUR: Rgb565 = Rgb565::from_rgb(0xFF, 0x79, 0x7B);

/// Stairs.
pub const BOTTOM_RIGHT_MARK_ROWS: [u8; START_FRAME_MARK_CELLS] =
    [0b10000, 0b11000, 0b11100, 0b11110, 0b11111];
