// Covers the picture shown from the start of the Core until Components draw.

use tinypane_core::constants::frame::TILE_SIZE;
use tinypane_core::constants::start_frame::{
    BOTTOM_LEFT_MARK_COLOUR, BOTTOM_LEFT_MARK_ROWS, BOTTOM_RIGHT_MARK_COLOUR,
    BOTTOM_RIGHT_MARK_ROWS, START_FRAME_BACKGROUND, START_FRAME_EDGE_COLOUR,
    START_FRAME_MARK_CELL_SIZE, START_FRAME_MARK_CELLS, START_FRAME_MARK_INSET,
    TOP_LEFT_MARK_COLOUR, TOP_LEFT_MARK_ROWS, TOP_RIGHT_MARK_COLOUR, TOP_RIGHT_MARK_ROWS,
};
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;

const MARK_SIZE: u16 = START_FRAME_MARK_CELL_SIZE * START_FRAME_MARK_CELLS as u16;
const PORTRAIT_BACKGROUND_PIXELS: usize = 147_844;

struct Mark {
    name: &'static str,
    colour: Rgb565,
    rows: [u8; START_FRAME_MARK_CELLS],
}

fn marks() -> [Mark; 4] {
    [
        Mark {
            name: "top left",
            colour: TOP_LEFT_MARK_COLOUR,
            rows: TOP_LEFT_MARK_ROWS,
        },
        Mark {
            name: "top right",
            colour: TOP_RIGHT_MARK_COLOUR,
            rows: TOP_RIGHT_MARK_ROWS,
        },
        Mark {
            name: "bottom left",
            colour: BOTTOM_LEFT_MARK_COLOUR,
            rows: BOTTOM_LEFT_MARK_ROWS,
        },
        Mark {
            name: "bottom right",
            colour: BOTTOM_RIGHT_MARK_COLOUR,
            rows: BOTTOM_RIGHT_MARK_ROWS,
        },
    ]
}

/// Top left, top right, bottom left, bottom right.
fn origins(orientation: Orientation) -> [(u16, u16); 4] {
    match orientation {
        Orientation::Portrait => [(8, 8), (272, 8), (8, 432), (272, 432)],
        Orientation::Landscape => [(8, 8), (432, 8), (8, 272), (432, 272)],
    }
}

fn pixel_at(frame: &Frame, x: u16, y: u16) -> Rgb565 {
    let start = (usize::from(y) * usize::from(frame.width()) + usize::from(x)) * 2;
    Rgb565::from_bytes([frame.bytes()[start], frame.bytes()[start + 1]])
}

fn is_edge(frame: &Frame, x: u16, y: u16) -> bool {
    x == 0 || y == 0 || x == frame.width() - 1 || y == frame.height() - 1
}

fn mark_box_bytes(frame: &Frame, origin: (u16, u16)) -> Vec<u8> {
    let mut bytes = Vec::new();
    for y in origin.1..origin.1 + MARK_SIZE {
        for x in origin.0..origin.0 + MARK_SIZE {
            bytes.extend_from_slice(&pixel_at(frame, x, y).to_bytes());
        }
    }
    bytes
}

fn assert_marks_match_their_rows(frame: &Frame, orientation: Orientation) {
    for (mark, origin) in marks().iter().zip(origins(orientation)) {
        for y in 0..MARK_SIZE {
            for x in 0..MARK_SIZE {
                let row = usize::from(y / START_FRAME_MARK_CELL_SIZE);
                let column = usize::from(x / START_FRAME_MARK_CELL_SIZE);
                let is_lit = (mark.rows[row] >> (START_FRAME_MARK_CELLS - 1 - column)) & 1 == 1;
                let expected = if is_lit {
                    mark.colour
                } else {
                    START_FRAME_BACKGROUND
                };
                assert!(
                    pixel_at(frame, origin.0 + x, origin.1 + y) == expected,
                    "{} mark, pixel ({x}, {y}) of its box",
                    mark.name
                );
            }
        }
    }
}

fn count_background(frame: &Frame) -> usize {
    let mut count = 0;
    for y in 0..frame.height() {
        for x in 0..frame.width() {
            if pixel_at(frame, x, y) == START_FRAME_BACKGROUND {
                count += 1;
            }
        }
    }
    count
}

fn assert_edge_line_and_nothing_else(frame: &Frame) {
    for y in 0..frame.height() {
        for x in 0..frame.width() {
            let is_edge_colour = pixel_at(frame, x, y) == START_FRAME_EDGE_COLOUR;
            assert_eq!(is_edge_colour, is_edge(frame, x, y), "pixel ({x}, {y})");
        }
    }
}

#[test]
fn the_portrait_start_frame_is_portrait_sized() {
    let frame = build_start_frame(Orientation::Portrait);

    assert_eq!(frame.orientation(), Orientation::Portrait);
    assert_eq!((frame.width(), frame.height()), (320, 480));
}

#[test]
fn portrait_is_near_black_everywhere_but_the_edge_and_the_marks() {
    let frame = build_start_frame(Orientation::Portrait);

    assert_eq!(count_background(&frame), PORTRAIT_BACKGROUND_PIXELS);
    assert!(pixel_at(&frame, 160, 240) == START_FRAME_BACKGROUND);
}

#[test]
fn portrait_has_a_different_mark_in_each_corner() {
    let frame = build_start_frame(Orientation::Portrait);

    assert_marks_match_their_rows(&frame, Orientation::Portrait);
}

#[test]
fn the_four_marks_are_different_pictures_in_four_different_colours() {
    let frame = build_start_frame(Orientation::Portrait);
    let boxes: Vec<Vec<u8>> = origins(Orientation::Portrait)
        .iter()
        .map(|origin| mark_box_bytes(&frame, *origin))
        .collect();
    let colours: Vec<[u8; 2]> = marks().iter().map(|mark| mark.colour.to_bytes()).collect();

    for first in 0..4 {
        for second in first + 1..4 {
            assert!(
                boxes[first] != boxes[second],
                "marks {first} and {second} are the same picture"
            );
            assert!(
                colours[first] != colours[second],
                "marks {first} and {second} share a colour"
            );
        }
    }
}

#[test]
fn portrait_has_the_edge_line_on_all_four_sides_and_nowhere_else() {
    let frame = build_start_frame(Orientation::Portrait);

    assert_edge_line_and_nothing_else(&frame);
}

#[test]
fn landscape_is_landscape_sized() {
    let frame = build_start_frame(Orientation::Landscape);

    assert_eq!(frame.orientation(), Orientation::Landscape);
    assert_eq!((frame.width(), frame.height()), (480, 320));
}

#[test]
fn landscape_has_the_same_count_of_background_pixels() {
    let frame = build_start_frame(Orientation::Landscape);

    assert_eq!(count_background(&frame), PORTRAIT_BACKGROUND_PIXELS);
}

#[test]
fn landscape_has_its_marks_at_the_landscape_origins() {
    let frame = build_start_frame(Orientation::Landscape);

    assert_marks_match_their_rows(&frame, Orientation::Landscape);
}

#[test]
fn landscape_has_the_edge_line_on_all_four_sides_and_nowhere_else() {
    let frame = build_start_frame(Orientation::Landscape);

    assert_edge_line_and_nothing_else(&frame);
}

#[test]
fn every_mark_box_lies_on_tile_borders_in_both_orientations() {
    for orientation in [Orientation::Portrait, Orientation::Landscape] {
        for (x, y) in origins(orientation) {
            assert_eq!(x % TILE_SIZE, 0, "{orientation:?} origin x {x}");
            assert_eq!(y % TILE_SIZE, 0, "{orientation:?} origin y {y}");
        }
        assert_eq!(MARK_SIZE % TILE_SIZE, 0);
    }
}

#[test]
fn every_mark_box_sits_the_inset_from_the_two_edges_of_its_corner() {
    for orientation in [Orientation::Portrait, Orientation::Landscape] {
        let frame = build_start_frame(orientation);
        let (width, height) = (frame.width(), frame.height());
        let from_constants = [
            (START_FRAME_MARK_INSET, START_FRAME_MARK_INSET),
            (
                width - START_FRAME_MARK_INSET - MARK_SIZE,
                START_FRAME_MARK_INSET,
            ),
            (
                START_FRAME_MARK_INSET,
                height - START_FRAME_MARK_INSET - MARK_SIZE,
            ),
            (
                width - START_FRAME_MARK_INSET - MARK_SIZE,
                height - START_FRAME_MARK_INSET - MARK_SIZE,
            ),
        ];
        assert_eq!(from_constants, origins(orientation), "{orientation:?}");
    }
}
