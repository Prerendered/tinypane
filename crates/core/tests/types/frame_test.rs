// Covers the pixel format and the Frame's own accessors.

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::types::frame::{Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;

const RED: Rgb565 = Rgb565::from_rgb(255, 0, 0);

fn changed_offsets(before: &[u8], after: &[u8]) -> Vec<usize> {
    before
        .iter()
        .zip(after)
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(offset, _)| offset)
        .collect()
}

#[test]
fn pure_red_converts_to_00_f8() {
    assert_eq!(Rgb565::from_rgb(255, 0, 0).to_bytes(), [0x00, 0xF8]);
}

#[test]
fn pure_blue_converts_to_1f_00() {
    assert_eq!(Rgb565::from_rgb(0, 0, 255).to_bytes(), [0x1F, 0x00]);
}

#[test]
fn pure_green_converts_to_e0_07() {
    assert_eq!(Rgb565::from_rgb(0, 255, 0).to_bytes(), [0xE0, 0x07]);
}

#[test]
fn white_converts_to_ff_ff() {
    assert_eq!(Rgb565::from_rgb(255, 255, 255).to_bytes(), [0xFF, 0xFF]);
}

#[test]
fn black_converts_to_zero_bytes() {
    assert_eq!(Rgb565::from_rgb(0, 0, 0).to_bytes(), [0, 0]);
}

#[test]
fn low_colour_bits_are_cut_not_rounded() {
    assert_eq!(Rgb565::from_rgb(7, 3, 7).to_bytes(), [0, 0]);
    assert_eq!(Rgb565::from_rgb(8, 4, 8).to_bytes(), [0x21, 0x08]);
}

#[test]
fn from_rgb_works_in_a_constant() {
    const BLUE: Rgb565 = Rgb565::from_rgb(0, 0, 255);
    assert_eq!(BLUE.to_bytes(), [0x1F, 0x00]);
}

#[test]
fn bytes_read_back_unchanged() {
    assert_eq!(Rgb565::from_bytes([0x12, 0x34]).to_bytes(), [0x12, 0x34]);
}

#[test]
fn rgb_read_back_is_exact_for_black_and_white() {
    assert_eq!(Rgb565::from_rgb(0, 0, 0).to_rgb(), [0, 0, 0]);
    assert_eq!(Rgb565::from_rgb(255, 255, 255).to_rgb(), [255, 255, 255]);
}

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

#[test]
fn rgb_read_back_converts_to_the_same_pixel_for_all_65536_values() {
    for word in 0..=u16::MAX {
        let pixel = Rgb565::from_bytes(word.to_le_bytes());
        let [red, green, blue] = pixel.to_rgb();
        assert!(Rgb565::from_rgb(red, green, blue) == pixel, "{word:#06X}");
    }
}

#[test]
fn rgb_read_back_expands_by_bit_replication_for_all_65536_values() {
    for word in 0..=u16::MAX {
        let pixel = Rgb565::from_bytes(word.to_le_bytes());
        assert_eq!(
            pixel.to_rgb(),
            expand_with_bit_replication(word),
            "{word:#06X}"
        );
    }
}

#[test]
fn pure_red_reads_back_as_ff_00_00() {
    assert_eq!(Rgb565::from_rgb(255, 0, 0).to_rgb(), [0xFF, 0x00, 0x00]);
}

#[test]
fn the_twelve_colour_roles_read_back_as_their_hex_values() {
    let roles: [(&str, u16, [u8; 3]); 12] = [
        ("bg", 0x0862, [0x08, 0x0C, 0x10]),
        ("surface", 0x10A3, [0x10, 0x14, 0x18]),
        ("raised", 0x1905, [0x18, 0x20, 0x29]),
        ("border", 0x2987, [0x29, 0x30, 0x39]),
        ("track", 0x31C8, [0x31, 0x38, 0x42]),
        ("strong", 0x638F, [0x63, 0x71, 0x7B]),
        ("fg", 0xE75D, [0xE7, 0xEB, 0xEF]),
        ("muted", 0x8CD4, [0x8C, 0x9A, 0xA5]),
        ("accent", 0x2E97, [0x29, 0xD3, 0xBD]),
        ("on-accent", 0x0104, [0x00, 0x20, 0x21]),
        ("warn", 0xF5A7, [0xF7, 0xB6, 0x39]),
        ("err", 0xFBCF, [0xFF, 0x79, 0x7B]),
    ];

    for (role, word, hex) in roles {
        assert_eq!(
            Rgb565::from_bytes(word.to_le_bytes()).to_rgb(),
            hex,
            "{role}"
        );
    }
}

#[test]
fn new_portrait_frame_is_black_and_320_by_480() {
    let frame = Frame::new(Orientation::Portrait);
    assert!(frame.orientation() == Orientation::Portrait);
    assert_eq!((frame.width(), frame.height()), (320, 480));
    assert_eq!(frame.bytes().len(), 307_200);
    assert_eq!(frame.bytes().len(), FULL_FRAME_BYTES);
    assert!(frame.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn new_landscape_frame_is_black_and_480_by_320() {
    let frame = Frame::new(Orientation::Landscape);
    assert!(frame.orientation() == Orientation::Landscape);
    assert_eq!((frame.width(), frame.height()), (480, 320));
    assert_eq!(frame.bytes().len(), 307_200);
    assert!(frame.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn set_pixel_changes_only_its_two_bytes_in_portrait() {
    assert_set_pixel_touches_only_its_bytes(Orientation::Portrait);
}

#[test]
fn set_pixel_changes_only_its_two_bytes_in_landscape() {
    assert_set_pixel_touches_only_its_bytes(Orientation::Landscape);
}

fn assert_set_pixel_touches_only_its_bytes(orientation: Orientation) {
    let mut frame = Frame::new(orientation);
    let before = frame.bytes().to_vec();
    frame.set_pixel(5, 2, RED);
    let start = (2 * usize::from(frame.width()) + 5) * 2;
    assert_eq!(changed_offsets(&before, frame.bytes()), vec![start + 1]);
    assert_eq!(&frame.bytes()[start..start + 2], &[0x00, 0xF8]);
}

#[test]
fn set_pixel_writes_both_bytes_of_a_colour() {
    let mut frame = Frame::new(Orientation::Portrait);
    let colour = Rgb565::from_rgb(0, 255, 0);
    frame.set_pixel(0, 0, colour);
    assert_eq!(&frame.bytes()[0..2], &colour.to_bytes());
    assert_eq!(
        changed_offsets(Frame::new(Orientation::Portrait).bytes(), frame.bytes()),
        vec![0, 1]
    );
}

#[test]
fn set_pixel_reaches_the_last_pixel_in_both_orientations() {
    for orientation in [Orientation::Portrait, Orientation::Landscape] {
        let mut frame = Frame::new(orientation);
        frame.set_pixel(frame.width() - 1, frame.height() - 1, RED);
        assert_eq!(&frame.bytes()[FULL_FRAME_BYTES - 2..], &[0x00, 0xF8]);
    }
}

#[test]
fn set_pixel_outside_the_frame_changes_nothing() {
    for orientation in [Orientation::Portrait, Orientation::Landscape] {
        let mut frame = Frame::new(orientation);
        let untouched = frame.clone();
        let (width, height) = (frame.width(), frame.height());
        frame.set_pixel(width, 0, RED);
        frame.set_pixel(width, 1, RED);
        frame.set_pixel(0, height, RED);
        frame.set_pixel(width, height, RED);
        frame.set_pixel(u16::MAX, u16::MAX, RED);
        frame.set_pixel(u16::MAX, 0, RED);
        frame.set_pixel(0, u16::MAX, RED);
        assert!(frame == untouched);
    }
}

#[test]
fn set_pixel_at_the_right_edge_does_not_land_on_the_next_row() {
    let mut frame = Frame::new(Orientation::Portrait);
    frame.set_pixel(320, 0, RED);
    assert_eq!(&frame.bytes()[640..642], &[0, 0]);
    assert!(frame.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn frames_with_the_same_pixels_are_equal_and_different_ones_are_not() {
    let mut a = Frame::new(Orientation::Portrait);
    let mut b = Frame::new(Orientation::Portrait);
    assert!(a == b);
    a.set_pixel(3, 3, RED);
    assert!(a != b);
    b.set_pixel(3, 3, RED);
    assert!(a == b);
    assert!(Frame::new(Orientation::Portrait) != Frame::new(Orientation::Landscape));
}

#[test]
fn a_cloned_frame_is_independent() {
    let original = Frame::new(Orientation::Portrait);
    let mut copy = original.clone();
    copy.set_pixel(1, 1, RED);
    assert!(original.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn default_native_frame_is_black_and_full_size() {
    let native = NativeFrame::default();
    assert_eq!(native.bytes().len(), FULL_FRAME_BYTES);
    assert!(native.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn native_frame_bytes_mut_writes_show_in_bytes() {
    let mut native = NativeFrame::default();
    native.bytes_mut()[10] = 0xAB;
    assert_eq!(native.bytes()[10], 0xAB);
    assert!(native != NativeFrame::default());
    assert_eq!(native.bytes_mut().len(), FULL_FRAME_BYTES);
}
