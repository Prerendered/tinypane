// Builds the picture shown from the start of the Core until Components draw.

use crate::constants::start_frame::{
    BOTTOM_LEFT_MARK_COLOUR, BOTTOM_LEFT_MARK_ROWS, BOTTOM_RIGHT_MARK_COLOUR,
    BOTTOM_RIGHT_MARK_ROWS, START_FRAME_BACKGROUND, START_FRAME_EDGE_COLOUR,
    START_FRAME_EDGE_WIDTH, START_FRAME_MARK_CELL_SIZE, START_FRAME_MARK_CELLS,
    START_FRAME_MARK_INSET, TOP_LEFT_MARK_COLOUR, TOP_LEFT_MARK_ROWS, TOP_RIGHT_MARK_COLOUR,
    TOP_RIGHT_MARK_ROWS,
};
use crate::types::frame::{Frame, Rgb565};
use crate::types::layout::Orientation;

const MARK_SIZE: u16 = START_FRAME_MARK_CELL_SIZE * START_FRAME_MARK_CELLS as u16;

/// Near-black, an edge line on all four sides and a different mark in each corner.
pub fn build_start_frame(orientation: Orientation) -> Frame {
    let mut frame = Frame::new(orientation);
    let (width, height) = (frame.width(), frame.height());
    for y in 0..height {
        for x in 0..width {
            let is_edge = x < START_FRAME_EDGE_WIDTH
                || y < START_FRAME_EDGE_WIDTH
                || x >= width - START_FRAME_EDGE_WIDTH
                || y >= height - START_FRAME_EDGE_WIDTH;
            frame.set_pixel(
                x,
                y,
                if is_edge {
                    START_FRAME_EDGE_COLOUR
                } else {
                    START_FRAME_BACKGROUND
                },
            );
        }
    }
    let far_x = width - START_FRAME_MARK_INSET - MARK_SIZE;
    let far_y = height - START_FRAME_MARK_INSET - MARK_SIZE;
    let marks = [
        (
            START_FRAME_MARK_INSET,
            START_FRAME_MARK_INSET,
            TOP_LEFT_MARK_ROWS,
            TOP_LEFT_MARK_COLOUR,
        ),
        (
            far_x,
            START_FRAME_MARK_INSET,
            TOP_RIGHT_MARK_ROWS,
            TOP_RIGHT_MARK_COLOUR,
        ),
        (
            START_FRAME_MARK_INSET,
            far_y,
            BOTTOM_LEFT_MARK_ROWS,
            BOTTOM_LEFT_MARK_COLOUR,
        ),
        (
            far_x,
            far_y,
            BOTTOM_RIGHT_MARK_ROWS,
            BOTTOM_RIGHT_MARK_COLOUR,
        ),
    ];
    for (origin_x, origin_y, rows, colour) in marks {
        draw_mark(&mut frame, origin_x, origin_y, &rows, colour);
    }
    frame
}

fn draw_mark(
    frame: &mut Frame,
    origin_x: u16,
    origin_y: u16,
    rows: &[u8; START_FRAME_MARK_CELLS],
    colour: Rgb565,
) {
    for (cell_y, row) in (0u16..).zip(rows) {
        for cell_x in 0..START_FRAME_MARK_CELLS as u16 {
            let leftmost_bit = START_FRAME_MARK_CELLS as u16 - 1 - cell_x;
            if row >> leftmost_bit & 1 == 0 {
                continue;
            }
            for dy in 0..START_FRAME_MARK_CELL_SIZE {
                for dx in 0..START_FRAME_MARK_CELL_SIZE {
                    frame.set_pixel(
                        origin_x + cell_x * START_FRAME_MARK_CELL_SIZE + dx,
                        origin_y + cell_y * START_FRAME_MARK_CELL_SIZE + dy,
                        colour,
                    );
                }
            }
        }
    }
}
