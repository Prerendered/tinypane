// Checks the pixels of the Test pictures and how they are sent.

use tinypane_core::constants::bring_up_test::{
    BLACK, BLUE, GREEN, GREEN_BAR_HEIGHT, LINE_WIDTH, LINES_BOX, RED, WHITE,
};
use tinypane_core::constants::screen::{BYTES_PER_PIXEL, COMMAND_PACKET_BYTES};
use tinypane_core::features::screen::bring_up_pictures::{
    build_lines_pixels, build_solid_pixels, send_pixels,
};
use tinypane_core::features::screen::command_packet::build_command;
use tinypane_core::types::frame::{DirtyRect, Rgb565};
use tinypane_core::types::screen::Command;

use crate::tools::recording_transport::RecordingTransport;

const LINES_ROW_BYTES: usize = LINES_BOX.width as usize * BYTES_PER_PIXEL;

fn rect(width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x: 3,
        y: 5,
        width,
        height,
    }
}

fn get_lines_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; BYTES_PER_PIXEL] {
    let start = y * LINES_ROW_BYTES + x * BYTES_PER_PIXEL;
    [pixels[start], pixels[start + 1]]
}

fn get_lines_row(pixels: &[u8], y: usize) -> &[u8] {
    &pixels[y * LINES_ROW_BYTES..(y + 1) * LINES_ROW_BYTES]
}

#[test]
fn solid_pixels_have_two_bytes_for_every_pixel_of_the_area() {
    let pixels = build_solid_pixels(RED, rect(32, 32));

    assert_eq!(pixels.len(), 32 * 32 * BYTES_PER_PIXEL);
}

#[test]
fn every_solid_pixel_is_the_colour_as_the_screen_receives_it() {
    for colour in [RED, GREEN, BLUE, WHITE, BLACK] {
        let pixels = build_solid_pixels(colour, rect(7, 3));

        assert!(
            pixels
                .chunks(BYTES_PER_PIXEL)
                .all(|pixel| pixel == colour.to_bytes()),
            "{colour:?}"
        );
    }
}

#[test]
fn a_solid_area_of_one_pixel_is_one_pixel() {
    let colour = Rgb565::from_rgb(0, 0xFF, 0);

    assert_eq!(build_solid_pixels(colour, rect(1, 1)), colour.to_bytes());
}

#[test]
fn the_lines_picture_fills_the_lines_box_exactly() {
    assert_eq!(build_lines_pixels().len(), 80_000);
}

#[test]
fn the_top_rows_of_the_lines_picture_are_a_green_bar() {
    let pixels = build_lines_pixels();

    for y in 0..usize::from(GREEN_BAR_HEIGHT) {
        for x in [0, 19, 20, 100, 199] {
            assert_eq!(get_lines_pixel(&pixels, x, y), GREEN.to_bytes(), "{x},{y}");
        }
    }
}

#[test]
fn below_the_bar_the_lines_are_columns_of_20_pixels_white_first() {
    let pixels = build_lines_pixels();
    let first_line_row = usize::from(GREEN_BAR_HEIGHT);

    for x in 0..usize::from(LINES_BOX.width) {
        let expected = if (x / usize::from(LINE_WIDTH)) % 2 == 0 {
            WHITE
        } else {
            BLACK
        };
        assert_eq!(
            get_lines_pixel(&pixels, x, first_line_row),
            expected.to_bytes(),
            "x {x}"
        );
    }
}

#[test]
fn the_line_boundaries_are_where_the_columns_end() {
    let pixels = build_lines_pixels();
    let row = usize::from(GREEN_BAR_HEIGHT);

    assert_eq!(get_lines_pixel(&pixels, 0, row), WHITE.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 19, row), WHITE.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 20, row), BLACK.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 39, row), BLACK.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 40, row), WHITE.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 180, row), BLACK.to_bytes());
    assert_eq!(get_lines_pixel(&pixels, 199, row), BLACK.to_bytes());
}

#[test]
fn every_row_below_the_bar_is_the_same_so_the_lines_run_straight() {
    let pixels = build_lines_pixels();
    let first_line_row = usize::from(GREEN_BAR_HEIGHT);

    assert_eq!(
        get_lines_row(&pixels, first_line_row),
        get_lines_row(&pixels, 199)
    );
    for y in first_line_row..200 {
        assert_eq!(
            get_lines_row(&pixels, y),
            get_lines_row(&pixels, first_line_row),
            "row {y}"
        );
    }
}

#[test]
fn the_first_write_is_the_command_alone() {
    let mut transport = RecordingTransport::new();
    let area = rect(4, 2);
    let pixels = build_solid_pixels(BLUE, area);

    send_pixels(&mut transport, area, &pixels, 64).unwrap();

    assert_eq!(transport.writes[0].len(), COMMAND_PACKET_BYTES);
    assert_eq!(
        transport.writes[0],
        build_command(Command::DisplayBitmap, area)
    );
}

#[test]
fn the_pixels_follow_in_writes_of_the_given_size_and_a_shorter_last_one() {
    let mut transport = RecordingTransport::new();
    let area = rect(10, 10);
    let pixels = build_solid_pixels(BLUE, area);

    send_pixels(&mut transport, area, &pixels, 64).unwrap();

    let sizes: Vec<usize> = transport.writes[1..].iter().map(Vec::len).collect();
    assert_eq!(sizes, [64, 64, 64, 8]);
    assert_eq!(transport.writes[1..].concat(), pixels);
}

#[test]
fn a_write_size_as_big_as_the_picture_sends_it_in_one_write() {
    let mut transport = RecordingTransport::new();
    let area = rect(10, 10);
    let pixels = build_solid_pixels(GREEN, area);

    send_pixels(&mut transport, area, &pixels, pixels.len()).unwrap();

    assert_eq!(transport.writes.len(), 2);
    assert_eq!(transport.writes[1], pixels);
}

#[test]
fn a_write_size_of_zero_sends_the_pixels_without_a_panic() {
    let mut transport = RecordingTransport::new();
    let area = rect(2, 2);
    let pixels = build_solid_pixels(RED, area);

    send_pixels(&mut transport, area, &pixels, 0).unwrap();

    assert_eq!(transport.writes[1..].concat(), pixels);
    assert!(transport.writes[1..].iter().all(|write| !write.is_empty()));
}

#[test]
fn half_the_pixels_are_sent_as_given_and_nothing_more() {
    let mut transport = RecordingTransport::new();
    let area = rect(10, 10);
    let pixels = build_solid_pixels(BLUE, area);
    let half = &pixels[..pixels.len() / 2];

    send_pixels(&mut transport, area, half, 64).unwrap();

    assert_eq!(transport.writes[1..].concat(), half);
}

#[test]
fn a_failing_write_is_returned_and_nothing_is_tried_after_it() {
    let mut transport = RecordingTransport::new().failing_at_write(2);
    let area = rect(10, 10);
    let pixels = build_solid_pixels(BLUE, area);

    let result = send_pixels(&mut transport, area, &pixels, 64);

    assert!(result.is_err());
    assert_eq!(transport.writes.len(), 2);
}
