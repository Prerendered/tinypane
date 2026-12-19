// Covers the two drawn Tray icons pixel by pixel.

use std::collections::BTreeSet;

use tinypane_core::platform::tray_icon_image::{build_icon_resource, draw_tray_icon};
use tinypane_core::types::tray::{TrayIconImage, TrayIconVariant};

const SIZES: [usize; 4] = [16, 20, 24, 32];
const VARIANTS: [TrayIconVariant; 2] = [TrayIconVariant::Normal, TrayIconVariant::Problem];

const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];
const HALO: [u8; 4] = [0, 0, 0, 255];
/// Blue, green, red, alpha of white.
const NORMAL_FILL: [u8; 4] = [0xff, 0xff, 0xff, 255];
/// Blue, green, red, alpha of the warning amber.
const PROBLEM_FILL: [u8; 4] = [0x39, 0xb6, 0xf7, 255];

const NORMAL_16: [&str; 16] = [
    "...##########...",
    "..##oooooooo##..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oo######oo#..",
    "..#oo######oo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..##oooooooo##..",
    "...##########...",
];

const PROBLEM_16: [&str; 16] = [
    "...##########...",
    "..##oooooooo##..",
    "..#oooooooooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooooooooo#..",
    "..#oooooooooo#..",
    "..#oooo##oooo#..",
    "..#oooo##oooo#..",
    "..#oooooooooo#..",
    "..##oooooooo##..",
    "...##########...",
];

fn fill_of(variant: TrayIconVariant) -> [u8; 4] {
    match variant {
        TrayIconVariant::Normal => NORMAL_FILL,
        TrayIconVariant::Problem => PROBLEM_FILL,
    }
}

fn pixel_at(image: &TrayIconImage, x: usize, y: usize) -> [u8; 4] {
    image.pixels[y * image.size + x]
}

fn picture_pixels(picture: &[&str; 16], fill: [u8; 4]) -> Vec<[u8; 4]> {
    picture
        .iter()
        .flat_map(|row| row.chars())
        .map(|symbol| match symbol {
            '.' => TRANSPARENT,
            '#' => HALO,
            'o' => fill,
            other => panic!("unknown symbol {other:?}"),
        })
        .collect()
}

#[test]
fn the_normal_icon_of_16_pixels_is_the_picture() {
    let image = draw_tray_icon(TrayIconVariant::Normal, 16);

    assert_eq!(image.size, 16);
    assert!(image.pixels == picture_pixels(&NORMAL_16, NORMAL_FILL));
}

#[test]
fn the_problem_icon_of_16_pixels_is_the_picture() {
    let image = draw_tray_icon(TrayIconVariant::Problem, 16);

    assert_eq!(image.size, 16);
    assert!(image.pixels == picture_pixels(&PROBLEM_16, PROBLEM_FILL));
}

#[test]
fn every_size_and_variant_has_size_squared_pixels_of_three_colours_only() {
    for size in SIZES {
        for variant in VARIANTS {
            let image = draw_tray_icon(variant, size);

            assert_eq!(image.size, size);
            assert_eq!(image.pixels.len(), size * size, "{variant:?} {size}");
            for pixel in &image.pixels {
                assert!(
                    *pixel == TRANSPARENT || *pixel == HALO || *pixel == fill_of(variant),
                    "{variant:?} {size}: {pixel:?}"
                );
            }
            assert!(
                image.pixels.contains(&fill_of(variant)),
                "{variant:?} {size}"
            );
            assert!(image.pixels.contains(&HALO), "{variant:?} {size}");
            assert!(image.pixels.contains(&TRANSPARENT), "{variant:?} {size}");
        }
    }
}

#[test]
fn every_icon_is_mirror_symmetric_left_to_right() {
    for size in SIZES {
        for variant in VARIANTS {
            let image = draw_tray_icon(variant, size);

            for y in 0..size {
                for x in 0..size {
                    assert_eq!(
                        pixel_at(&image, x, y),
                        pixel_at(&image, size - 1 - x, y),
                        "{variant:?} {size} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn no_fill_pixel_touches_a_transparent_pixel_or_the_border() {
    for size in SIZES {
        for variant in VARIANTS {
            let image = draw_tray_icon(variant, size);
            let fill = fill_of(variant);

            for y in 0..size {
                for x in 0..size {
                    if pixel_at(&image, x, y) != fill {
                        continue;
                    }
                    assert!(
                        x > 0 && y > 0 && x + 1 < size && y + 1 < size,
                        "{variant:?} {size}: fill on the border at {x},{y}"
                    );
                    for (neighbour_x, neighbour_y) in
                        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                    {
                        assert_ne!(
                            pixel_at(&image, neighbour_x, neighbour_y),
                            TRANSPARENT,
                            "{variant:?} {size}: fill at {x},{y} touches transparent"
                        );
                    }
                }
            }
        }
    }
}

fn fill_positions(variant: TrayIconVariant, size: usize) -> BTreeSet<(usize, usize)> {
    let image = draw_tray_icon(variant, size);
    let fill = fill_of(variant);
    (0..size * size)
        .filter(|index| image.pixels[*index] == fill)
        .map(|index| (index % size, index / size))
        .collect()
}

#[test]
fn the_variants_differ_in_shape_not_only_in_colour() {
    for size in SIZES {
        assert_ne!(
            fill_positions(TrayIconVariant::Normal, size),
            fill_positions(TrayIconVariant::Problem, size),
            "size {size}"
        );
    }
}

#[test]
fn the_smallest_shape_that_is_big_enough_is_chosen_else_the_largest() {
    let wanted_and_given = [
        (1, 16),
        (16, 16),
        (17, 20),
        (20, 20),
        (21, 24),
        (24, 24),
        (25, 32),
        (28, 32),
        (32, 32),
        (40, 32),
        (48, 32),
    ];

    for (wanted, given) in wanted_and_given {
        for variant in VARIANTS {
            let image = draw_tray_icon(variant, wanted);

            assert_eq!(image.size, given, "wanted {wanted}");
            assert_eq!(image.pixels.len(), given * given, "wanted {wanted}");
        }
    }
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn read_i32(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn read_u16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

#[test]
fn a_drawn_icon_becomes_a_resource_of_the_right_length_and_header() {
    for size in SIZES {
        for variant in VARIANTS {
            let image = draw_tray_icon(variant, size);

            let bytes = build_icon_resource(&image);

            assert_eq!(bytes.len(), 40 + size * size * 4 + 4 * size, "{size}");
            assert_eq!(read_u32(&bytes, 0), 40);
            assert_eq!(read_i32(&bytes, 4), size as i32);
            assert_eq!(
                read_i32(&bytes, 8),
                2 * size as i32,
                "the height is doubled"
            );
            assert_eq!(read_u16(&bytes, 12), 1);
            assert_eq!(read_u16(&bytes, 14), 32);
            assert!(bytes[16..40].iter().all(|byte| *byte == 0));
        }
    }
}

/// An 8-pixel image in which every row and every column is told apart, with a hole pattern.
fn build_marked_image() -> TrayIconImage {
    let size = 8;
    let pixels = (0..size * size)
        .map(|index| {
            let (x, y) = (index % size, index / size);
            // Transparent where x is 0, 3 or 7 on even rows, and on the whole last row.
            let is_transparent = y == size - 1 || (y % 2 == 0 && matches!(x, 0 | 3 | 7));
            if is_transparent {
                TRANSPARENT
            } else {
                [x as u8 + 1, y as u8 + 1, 100 + index as u8, 255]
            }
        })
        .collect();
    TrayIconImage { size, pixels }
}

#[test]
fn the_resource_has_the_bottom_pixel_row_first() {
    let image = build_marked_image();

    let bytes = build_icon_resource(&image);

    for file_row in 0..image.size {
        let image_row = image.size - 1 - file_row;
        for x in 0..image.size {
            let at = 40 + (file_row * image.size + x) * 4;
            assert_eq!(
                bytes[at..at + 4],
                pixel_at(&image, x, image_row),
                "file row {file_row}, column {x}"
            );
        }
    }
}

#[test]
fn a_mask_bit_is_one_exactly_where_alpha_is_zero_bottom_row_first_leftmost_in_the_highest_bit() {
    let image = build_marked_image();

    let bytes = build_icon_resource(&image);

    let mask = &bytes[40 + image.size * image.size * 4..];
    assert_eq!(mask.len(), 4 * image.size, "each row is padded to 4 bytes");
    for file_row in 0..image.size {
        let image_row = image.size - 1 - file_row;
        let row = &mask[file_row * 4..file_row * 4 + 4];
        let mut expected_byte = 0u8;
        for x in 0..image.size {
            if pixel_at(&image, x, image_row)[3] == 0 {
                expected_byte |= 0x80 >> x;
            }
        }
        assert_eq!(row[0], expected_byte, "file row {file_row}");
        assert_eq!(row[1..], [0, 0, 0], "padding of file row {file_row}");
    }
}

#[test]
fn the_mask_of_a_drawn_icon_marks_its_transparent_corners() {
    let image = draw_tray_icon(TrayIconVariant::Normal, 16);

    let bytes = build_icon_resource(&image);

    let mask = &bytes[40 + 16 * 16 * 4..];
    // The first file row is the last image row: "...##########...".
    assert_eq!(mask[..2], [0b1110_0000, 0b0000_0111]);
    // The middle of the icon is opaque.
    assert_eq!(mask[8 * 4..8 * 4 + 2], [0b1100_0000, 0b0000_0011]);
}
