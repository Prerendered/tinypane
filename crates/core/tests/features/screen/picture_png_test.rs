// Covers saving what the Screen shows.

use std::io::Cursor;

use tinypane_core::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::features::screen::picture_png::encode_picture_png;
use tinypane_core::types::frame::NativeFrame;

const WIDTH: usize = SCREEN_WIDTH as usize;
const HEIGHT: usize = SCREEN_HEIGHT as usize;
const RGB_BYTES_PER_PIXEL: usize = 3;

/// Bit replication: the top bits of each channel are repeated in its low bits, so full red, green
/// and blue all become 0xFF. Written out again so the test does not lean on
/// the code it checks.
fn expand_with_bit_replication(word: u16) -> [u8; 3] {
    let red = (word >> 11) as u8;
    let green = ((word >> 5) & 0x3F) as u8;
    let blue = (word & 0x1F) as u8;
    [
        (red << 3) | (red >> 2),
        (green << 2) | (green >> 4),
        (blue << 3) | (blue >> 2),
    ]
}

/// A word that differs between neighbours in both directions, so a swapped row and column or a
/// shifted row shows.
fn build_word(x: usize, y: usize) -> u16 {
    ((x * 97) ^ (y * 1013) ^ (x * y)) as u16
}

fn build_patterned_native_frame() -> NativeFrame {
    let mut native_frame = NativeFrame::default();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let offset = (y * WIDTH + x) * BYTES_PER_PIXEL;
            native_frame.bytes_mut()[offset..offset + BYTES_PER_PIXEL]
                .copy_from_slice(&build_word(x, y).to_le_bytes());
        }
    }
    native_frame
}

struct DecodedPicture {
    width: u32,
    height: u32,
    color_type: png::ColorType,
    bit_depth: png::BitDepth,
    pixels: Vec<u8>,
}

fn decode(png_bytes: &[u8]) -> DecodedPicture {
    let mut reader = png::Decoder::new(Cursor::new(png_bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    DecodedPicture {
        width: info.width,
        height: info.height,
        color_type: info.color_type,
        bit_depth: info.bit_depth,
        pixels,
    }
}

fn read_pixel(picture: &DecodedPicture, x: usize, y: usize) -> [u8; 3] {
    let offset = (y * WIDTH + x) * RGB_BYTES_PER_PIXEL;
    picture.pixels[offset..offset + RGB_BYTES_PER_PIXEL]
        .try_into()
        .unwrap()
}

#[test]
fn a_native_frame_with_different_pixels_everywhere_survives_encoding_and_decoding() {
    let png_bytes = encode_picture_png(&build_patterned_native_frame()).unwrap();

    let picture = decode(&png_bytes);

    assert_eq!(
        (picture.width, picture.height),
        (u32::from(SCREEN_WIDTH), u32::from(SCREEN_HEIGHT))
    );
    assert_eq!(picture.color_type, png::ColorType::Rgb);
    assert_eq!(picture.bit_depth, png::BitDepth::Eight);
    assert_eq!(picture.pixels.len(), WIDTH * HEIGHT * RGB_BYTES_PER_PIXEL);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            assert_eq!(
                read_pixel(&picture, x, y),
                expand_with_bit_replication(build_word(x, y)),
                "pixel ({x}, {y})"
            );
        }
    }
}

#[test]
fn the_first_and_last_pixel_and_the_ends_of_a_row_land_where_they_were() {
    let png_bytes = encode_picture_png(&build_patterned_native_frame()).unwrap();

    let picture = decode(&png_bytes);

    for (x, y) in [
        (0, 0),
        (WIDTH - 1, 0),
        (0, HEIGHT - 1),
        (WIDTH - 1, HEIGHT - 1),
    ] {
        assert_eq!(
            read_pixel(&picture, x, y),
            expand_with_bit_replication(build_word(x, y)),
            "pixel ({x}, {y})"
        );
    }
}

#[test]
fn a_black_native_frame_gives_black_pixels() {
    let png_bytes = encode_picture_png(&NativeFrame::default()).unwrap();

    let picture = decode(&png_bytes);

    assert!(picture.pixels.iter().all(|byte| *byte == 0));
}

#[test]
fn a_white_native_frame_gives_white_pixels_not_f8_fc_f8() {
    let mut native_frame = NativeFrame::default();
    native_frame.bytes_mut().fill(0xFF);

    let picture = decode(&encode_picture_png(&native_frame).unwrap());

    assert!(picture.pixels.iter().all(|byte| *byte == 0xFF));
}

#[test]
fn encoding_the_same_frame_twice_gives_the_same_bytes() {
    let native_frame = build_patterned_native_frame();

    assert_eq!(
        encode_picture_png(&native_frame).unwrap(),
        encode_picture_png(&native_frame).unwrap()
    );
}
