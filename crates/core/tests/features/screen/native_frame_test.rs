// Covers the rotation to the native portrait and the cutting of pixels.

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::features::screen::native_frame::{
    copy_dirty_rect, copy_dirty_rect_pixels, rotate_to_native,
};
use tinypane_core::types::frame::{DirtyRect, Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;

const NATIVE_WIDTH: usize = 320;

fn patterned_pixel(x: u16, y: u16) -> Rgb565 {
    let value = (u32::from(x) * 480 + u32::from(y)) as u16;
    Rgb565::from_bytes(value.to_le_bytes())
}

fn patterned_frame(orientation: Orientation) -> Frame {
    let mut frame = Frame::new(orientation);
    for y in 0..frame.height() {
        for x in 0..frame.width() {
            frame.set_pixel(x, y, patterned_pixel(x, y));
        }
    }
    frame
}

fn native_pixel(native: &NativeFrame, x: usize, y: usize) -> [u8; 2] {
    let start = (y * NATIVE_WIDTH + x) * 2;
    [native.bytes()[start], native.bytes()[start + 1]]
}

fn rotated(frame: &Frame) -> NativeFrame {
    let mut native = NativeFrame::default();
    rotate_to_native(frame, &mut native);
    native
}

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

fn copied(native: &NativeFrame, dirty_rect: DirtyRect) -> Vec<u8> {
    let mut pixels = Vec::new();
    copy_dirty_rect_pixels(native, dirty_rect, &mut pixels);
    pixels
}

#[test]
fn portrait_frame_is_copied_unchanged() {
    let frame = patterned_frame(Orientation::Portrait);
    let native = rotated(&frame);
    assert!(native.bytes() == frame.bytes());
}

#[test]
fn landscape_corners_land_on_the_rotated_corners() {
    let red = Rgb565::from_rgb(255, 0, 0);
    let cases = [
        ((0, 0), (319, 0)),
        ((479, 0), (319, 479)),
        ((0, 319), (0, 0)),
        ((479, 319), (0, 479)),
        ((17, 5), (314, 17)),
    ];
    for ((frame_x, frame_y), (native_x, native_y)) in cases {
        let mut frame = Frame::new(Orientation::Landscape);
        frame.set_pixel(frame_x, frame_y, red);
        let native = rotated(&frame);
        assert_eq!(
            native_pixel(&native, native_x, native_y),
            red.to_bytes(),
            "frame ({frame_x}, {frame_y})"
        );
        let lit = native.bytes().chunks(2).filter(|p| *p != [0, 0]).count();
        assert_eq!(lit, 1, "frame ({frame_x}, {frame_y}) lit one pixel only");
    }
}

#[test]
fn rotating_a_landscape_frame_back_gives_the_original_pixels() {
    let frame = patterned_frame(Orientation::Landscape);
    let native = rotated(&frame);
    let mut checked = 0;
    for y in 0..frame.height() {
        for x in 0..frame.width() {
            let native_x = 319 - usize::from(y);
            let native_y = usize::from(x);
            let start = (usize::from(y) * usize::from(frame.width()) + usize::from(x)) * 2;
            assert_eq!(
                native_pixel(&native, native_x, native_y),
                [frame.bytes()[start], frame.bytes()[start + 1]],
                "frame ({x}, {y})"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 153_600);
}

#[test]
fn rotating_overwrites_everything_a_reused_native_frame_held() {
    let mut native = NativeFrame::default();
    native.bytes_mut().fill(0xFF);
    rotate_to_native(&Frame::new(Orientation::Portrait), &mut native);
    assert!(native.bytes().iter().all(|byte| *byte == 0));

    native.bytes_mut().fill(0xFF);
    rotate_to_native(&Frame::new(Orientation::Landscape), &mut native);
    assert!(native.bytes().iter().all(|byte| *byte == 0));
}

#[test]
fn a_reused_native_frame_keeps_nothing_of_the_previous_frame() {
    let mut native = NativeFrame::default();
    rotate_to_native(&patterned_frame(Orientation::Landscape), &mut native);
    let mut second = Frame::new(Orientation::Portrait);
    second.set_pixel(1, 1, Rgb565::from_rgb(0, 0, 255));
    rotate_to_native(&second, &mut native);
    assert!(native == rotated(&second));
}

#[test]
fn rotating_does_not_change_the_frame() {
    let frame = patterned_frame(Orientation::Landscape);
    let untouched = frame.clone();
    let _ = rotated(&frame);
    assert!(frame == untouched);
}

#[test]
fn a_rect_gives_its_rows_in_order() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(8, 16, 16, 8));
    assert_eq!(pixels.len(), 256);
    let mut expected = Vec::new();
    for y in 16..24 {
        let start = (y * NATIVE_WIDTH + 8) * 2;
        expected.extend_from_slice(&native.bytes()[start..start + 32]);
    }
    assert_eq!(pixels, expected);
}

#[test]
fn the_whole_screen_gives_exactly_the_native_bytes() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(0, 0, 320, 480));
    assert_eq!(pixels.len(), FULL_FRAME_BYTES);
    assert!(pixels == native.bytes());
}

#[test]
fn the_last_pixel_gives_the_last_two_bytes() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(319, 479, 1, 1));
    assert_eq!(pixels, native.bytes()[FULL_FRAME_BYTES - 2..].to_vec());
}

#[test]
fn old_content_of_the_buffer_is_gone() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let mut pixels = vec![0xEE; 1000];
    copy_dirty_rect_pixels(&native, rect(0, 0, 1, 1), &mut pixels);
    assert_eq!(pixels.len(), 2);
    assert_eq!(pixels, native.bytes()[0..2].to_vec());

    copy_dirty_rect_pixels(&native, rect(0, 0, 0, 0), &mut pixels);
    assert!(pixels.is_empty());
}

#[test]
fn copying_twice_gives_the_same_bytes() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let mut pixels = Vec::new();
    copy_dirty_rect_pixels(&native, rect(40, 40, 40, 40), &mut pixels);
    let first = pixels.clone();
    copy_dirty_rect_pixels(&native, rect(40, 40, 40, 40), &mut pixels);
    assert_eq!(pixels, first);
    assert_eq!(pixels.len(), 40 * 40 * 2);
}

#[test]
fn a_rect_over_the_right_edge_gives_fewer_bytes_without_panicking() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(312, 0, 16, 8));
    assert!(pixels.len() < 16 * 8 * 2);
}

#[test]
fn a_rect_over_the_bottom_edge_gives_fewer_bytes_without_panicking() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(0, 472, 8, 16));
    assert!(pixels.len() < 8 * 16 * 2);
}

#[test]
fn a_rect_over_both_edges_gives_fewer_bytes_without_panicking() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    let pixels = copied(&native, rect(316, 476, 16, 16));
    assert!(pixels.len() < 16 * 16 * 2);
}

#[test]
fn a_rect_outside_the_screen_gives_fewer_bytes_without_panicking() {
    let native = rotated(&patterned_frame(Orientation::Portrait));
    for outside in [
        rect(320, 0, 8, 8),
        rect(0, 480, 8, 8),
        rect(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
        rect(0, 0, u16::MAX, u16::MAX),
        rect(u16::MAX, 0, 8, 8),
    ] {
        let pixels = copied(&native, outside);
        let asked = usize::from(outside.width) * usize::from(outside.height) * 2;
        assert!(pixels.len() < asked, "{outside:?}");
        assert!(pixels.len() <= FULL_FRAME_BYTES, "{outside:?}");
    }
}

/// Every pixel of `native` that lies in `area`, and only those, must come from `source`;
/// everything else must still be `before`'s.
fn assert_only_area_changed(
    native: &NativeFrame,
    before: &NativeFrame,
    source: &NativeFrame,
    area: DirtyRect,
) {
    for y in 0..480usize {
        for x in 0..NATIVE_WIDTH {
            let is_inside = x >= usize::from(area.x)
                && x < usize::from(area.x) + usize::from(area.width)
                && y >= usize::from(area.y)
                && y < usize::from(area.y) + usize::from(area.height);
            let expected = if is_inside { source } else { before };
            assert_eq!(
                native_pixel(native, x, y),
                native_pixel(expected, x, y),
                "pixel ({x}, {y})"
            );
        }
    }
}

#[test]
fn copying_a_rect_changes_only_the_rect_to_the_sources_pixels() {
    let source = rotated(&patterned_frame(Orientation::Portrait));
    let before = NativeFrame::default();
    let mut target = before.clone();
    let area = rect(16, 24, 40, 40);

    copy_dirty_rect(&source, area, &mut target);

    assert_only_area_changed(&target, &before, &source, area);
}

#[test]
fn copying_the_full_screen_gives_an_equal_native_frame() {
    let source = rotated(&patterned_frame(Orientation::Landscape));
    let mut target = NativeFrame::default();

    copy_dirty_rect(&source, rect(0, 0, 320, 480), &mut target);

    assert!(target == source);
}

#[test]
fn copying_a_rect_over_the_right_or_bottom_edge_changes_only_what_is_inside() {
    let source = rotated(&patterned_frame(Orientation::Portrait));
    for area in [
        rect(312, 0, 16, 8),
        rect(0, 472, 8, 16),
        rect(316, 476, 16, 16),
    ] {
        let before = NativeFrame::default();
        let mut target = before.clone();

        copy_dirty_rect(&source, area, &mut target);

        assert_only_area_changed(&target, &before, &source, area);
    }
}

#[test]
fn copying_a_rect_outside_the_screen_changes_nothing_and_does_not_panic() {
    let source = rotated(&patterned_frame(Orientation::Portrait));
    for outside in [
        rect(320, 0, 8, 8),
        rect(0, 480, 8, 8),
        rect(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
        rect(u16::MAX, 0, 8, 8),
    ] {
        let before = NativeFrame::default();
        let mut target = before.clone();

        copy_dirty_rect(&source, outside, &mut target);

        assert!(target == before, "{outside:?}");
    }
}

#[test]
fn copying_a_rect_wider_and_taller_than_the_screen_copies_the_whole_screen() {
    let source = rotated(&patterned_frame(Orientation::Portrait));
    let mut target = NativeFrame::default();

    copy_dirty_rect(&source, rect(0, 0, u16::MAX, u16::MAX), &mut target);

    assert!(target == source);
}

#[test]
fn copying_an_empty_rect_changes_nothing() {
    let source = rotated(&patterned_frame(Orientation::Portrait));
    let before = NativeFrame::default();
    let mut target = before.clone();

    copy_dirty_rect(&source, rect(8, 8, 0, 16), &mut target);
    copy_dirty_rect(&source, rect(8, 8, 16, 0), &mut target);

    assert!(target == before);
}
