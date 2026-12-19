// Covers which parts of a Frame count as changed.

use tinypane_core::constants::frame::TILE_SIZE;
use tinypane_core::features::screen::native_frame::rotate_to_native;
use tinypane_core::features::screen::tile_differ::calculate_dirty_rects;
use tinypane_core::types::frame::{DirtyRect, Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;

const WIDTH: usize = 320;
const HEIGHT: usize = 480;
const TILE: usize = TILE_SIZE as usize;
const TILE_COLUMNS: usize = WIDTH / TILE;
const TILE_ROWS: usize = HEIGHT / TILE;
const FILL: [u8; 2] = [0x34, 0x12];

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

/// A rect of whole Tiles, given in Tile units.
fn tiles(column: u16, row: u16, columns: u16, rows: u16) -> DirtyRect {
    let size = TILE_SIZE;
    rect(column * size, row * size, columns * size, rows * size)
}

fn fill_area(native: &mut NativeFrame, x: usize, y: usize, width: usize, height: usize) {
    for row in y..y + height {
        for column in x..x + width {
            let start = (row * WIDTH + column) * 2;
            native.bytes_mut()[start..start + 2].copy_from_slice(&FILL);
        }
    }
}

fn fill_tile(native: &mut NativeFrame, column: usize, row: usize) {
    fill_area(native, column * TILE, row * TILE, TILE, TILE);
}

fn black() -> NativeFrame {
    NativeFrame::default()
}

fn changed(newest: &NativeFrame) -> Vec<DirtyRect> {
    calculate_dirty_rects(Some(&black()), newest).collect()
}

fn patterned() -> NativeFrame {
    let mut native = NativeFrame::default();
    for (index, byte) in native.bytes_mut().iter_mut().enumerate() {
        *byte = (index.wrapping_mul(31) % 251) as u8;
    }
    native
}

fn changed_tiles(last: &NativeFrame, newest: &NativeFrame) -> Vec<bool> {
    let mut result = vec![false; TILE_COLUMNS * TILE_ROWS];
    for tile_row in 0..TILE_ROWS {
        for tile_column in 0..TILE_COLUMNS {
            result[tile_row * TILE_COLUMNS + tile_column] = (0..TILE).any(|line| {
                let start = ((tile_row * TILE + line) * WIDTH + tile_column * TILE) * 2;
                last.bytes()[start..start + TILE * 2] != newest.bytes()[start..start + TILE * 2]
            });
        }
    }
    result
}

/// Checks every rule of the Dirty rects at once and returns them.
fn assert_exact_cover(last: &NativeFrame, newest: &NativeFrame) -> Vec<DirtyRect> {
    let rects: Vec<DirtyRect> = calculate_dirty_rects(Some(last), newest).collect();
    let expected = changed_tiles(last, newest);
    let mut covered = vec![0u8; TILE_COLUMNS * TILE_ROWS];
    for dirty_rect in &rects {
        let (x, y) = (usize::from(dirty_rect.x), usize::from(dirty_rect.y));
        let (width, height) = (
            usize::from(dirty_rect.width),
            usize::from(dirty_rect.height),
        );
        assert!(width > 0 && height > 0, "empty {dirty_rect:?}");
        assert!(
            x % TILE == 0 && y % TILE == 0,
            "not on a Tile border {dirty_rect:?}"
        );
        assert!(
            width % TILE == 0 && height % TILE == 0,
            "not whole Tiles {dirty_rect:?}"
        );
        assert!(
            x + width <= WIDTH && y + height <= HEIGHT,
            "outside {dirty_rect:?}"
        );
        for tile_row in y / TILE..(y + height) / TILE {
            for tile_column in x / TILE..(x + width) / TILE {
                covered[tile_row * TILE_COLUMNS + tile_column] += 1;
            }
        }
    }
    for (index, (count, is_changed)) in covered.iter().zip(&expected).enumerate() {
        let tile = (index % TILE_COLUMNS, index / TILE_COLUMNS);
        assert!(*count <= 1, "Tile {tile:?} covered {count} times");
        assert_eq!(*count == 1, *is_changed, "Tile {tile:?}");
    }
    for pair in rects.windows(2) {
        let (before, after) = (&pair[0], &pair[1]);
        assert!(
            (before.y, before.x) < (after.y, after.x),
            "order: {before:?} then {after:?}"
        );
    }
    rects
}

struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

#[test]
fn identical_black_frames_give_no_dirty_rects() {
    assert_eq!(calculate_dirty_rects(Some(&black()), &black()).count(), 0);
}

#[test]
fn identical_patterned_frames_give_no_dirty_rects() {
    assert_eq!(
        calculate_dirty_rects(Some(&patterned()), &patterned()).count(),
        0
    );
}

#[test]
fn one_changed_pixel_gives_one_tile() {
    let mut newest = black();
    fill_area(&mut newest, 100, 100, 1, 1);
    assert_eq!(changed(&newest), vec![rect(96, 96, 8, 8)]);
}

#[test]
fn one_changed_pixel_at_each_corner_gives_the_corner_tile() {
    let cases = [
        ((0, 0), rect(0, 0, 8, 8)),
        ((319, 0), rect(312, 0, 8, 8)),
        ((0, 479), rect(0, 472, 8, 8)),
        ((319, 479), rect(312, 472, 8, 8)),
    ];
    for ((x, y), expected) in cases {
        let mut newest = black();
        fill_area(&mut newest, x, y, 1, 1);
        assert_eq!(changed(&newest), vec![expected], "pixel ({x}, {y})");
    }
}

#[test]
fn pixels_on_both_sides_of_a_tile_border_give_neighbouring_tiles() {
    let mut newest = black();
    fill_area(&mut newest, 7, 7, 1, 1);
    fill_area(&mut newest, 8, 7, 1, 1);
    assert_eq!(changed(&newest), vec![rect(0, 0, 16, 8)]);
}

#[test]
fn several_changed_pixels_in_one_tile_give_one_tile() {
    let mut newest = black();
    fill_area(&mut newest, 96, 96, 1, 1);
    fill_area(&mut newest, 103, 103, 1, 1);
    assert_eq!(changed(&newest), vec![rect(96, 96, 8, 8)]);
}

#[test]
fn a_change_in_only_the_low_byte_of_a_pixel_is_found() {
    let mut newest = black();
    let blue = Rgb565::from_rgb(0, 0, 255).to_bytes();
    newest.bytes_mut()[(50 * WIDTH + 60) * 2..][..2].copy_from_slice(&blue);
    assert_eq!(changed(&newest), vec![rect(56, 48, 8, 8)]);
}

#[test]
fn a_change_in_only_the_high_byte_of_a_pixel_is_found() {
    let mut newest = black();
    let red = Rgb565::from_rgb(255, 0, 0).to_bytes();
    newest.bytes_mut()[(50 * WIDTH + 60) * 2..][..2].copy_from_slice(&red);
    assert_eq!(changed(&newest), vec![rect(56, 48, 8, 8)]);
}

#[test]
fn a_changed_40_by_40_area_on_the_grid_is_one_rect() {
    let mut newest = black();
    fill_area(&mut newest, 40, 80, 40, 40);
    assert_eq!(changed(&newest), vec![rect(40, 80, 40, 40)]);
}

#[test]
fn a_changed_40_by_40_area_off_the_tile_borders_is_one_larger_rect() {
    let mut newest = black();
    fill_area(&mut newest, 44, 84, 40, 40);
    assert_eq!(changed(&newest), vec![rect(40, 80, 48, 48)]);
}

#[test]
fn a_full_row_of_changed_tiles_is_one_rect() {
    let mut newest = black();
    fill_area(&mut newest, 0, 16, 320, 8);
    assert_eq!(changed(&newest), vec![rect(0, 16, 320, 8)]);
}

#[test]
fn two_separate_areas_in_the_same_tile_rows_give_two_rects_left_first() {
    let mut newest = black();
    fill_area(&mut newest, 200, 80, 16, 16);
    fill_area(&mut newest, 16, 80, 16, 16);
    assert_eq!(
        changed(&newest),
        vec![rect(16, 80, 16, 16), rect(200, 80, 16, 16)]
    );
}

#[test]
fn two_areas_at_different_heights_are_ordered_by_top_edge() {
    let mut newest = black();
    fill_area(&mut newest, 16, 200, 8, 8);
    fill_area(&mut newest, 200, 40, 8, 8);
    assert_eq!(
        changed(&newest),
        vec![rect(200, 40, 8, 8), rect(16, 200, 8, 8)]
    );
}

#[test]
fn an_l_shape_is_covered_once_by_the_merge_rule() {
    let mut newest = black();
    for row in 3..6 {
        fill_tile(&mut newest, 2, row);
    }
    for column in 3..6 {
        fill_tile(&mut newest, column, 5);
    }
    let rects = assert_exact_cover(&black(), &newest);
    assert_eq!(rects, vec![tiles(2, 3, 1, 3), tiles(3, 5, 3, 1)]);
}

#[test]
fn a_u_shape_is_covered_once_by_the_merge_rule() {
    let mut newest = black();
    for row in 3..7 {
        fill_tile(&mut newest, 2, row);
        fill_tile(&mut newest, 5, row);
    }
    for column in 3..5 {
        fill_tile(&mut newest, column, 6);
    }
    let rects = assert_exact_cover(&black(), &newest);
    assert_eq!(
        rects,
        vec![tiles(2, 3, 1, 4), tiles(5, 3, 1, 4), tiles(3, 6, 2, 1)]
    );
}

#[test]
fn a_ring_with_an_unchanged_middle_is_covered_once_by_the_merge_rule() {
    let mut newest = black();
    for column in 2..7 {
        fill_tile(&mut newest, column, 3);
        fill_tile(&mut newest, column, 7);
    }
    for row in 4..7 {
        fill_tile(&mut newest, 2, row);
        fill_tile(&mut newest, 6, row);
    }
    let rects = assert_exact_cover(&black(), &newest);
    assert_eq!(
        rects,
        vec![
            tiles(2, 3, 5, 1),
            tiles(2, 4, 1, 4),
            tiles(6, 4, 1, 4),
            tiles(3, 7, 3, 1),
        ]
    );
}

#[test]
fn a_staircase_is_covered_once_without_touching_unchanged_tiles() {
    let mut newest = black();
    for step in 0..6 {
        for column in step..6 {
            fill_tile(&mut newest, column, step);
        }
    }
    assert_exact_cover(&black(), &newest);
}

#[test]
fn random_changes_are_covered_exactly_and_never_overlap() {
    let mut random = Xorshift(0x2545_F491_4F6C_DD1D);
    let base = black();
    for round in 0..300 {
        let mut newest = base.clone();
        if round % 2 == 0 {
            for _ in 0..=random.below(40) {
                let offset = random.below(WIDTH * HEIGHT) * 2 + random.below(2);
                newest.bytes_mut()[offset] ^= 1 + random.below(255) as u8;
            }
        } else {
            for _ in 0..=random.below(6) {
                let (width, height) = (1 + random.below(60), 1 + random.below(60));
                let x = random.below(WIDTH - width + 1);
                let y = random.below(HEIGHT - height + 1);
                fill_area(&mut newest, x, y, width, height);
            }
        }
        assert_exact_cover(&base, &newest);
    }
}

#[test]
fn random_changes_against_a_patterned_frame_are_covered_exactly() {
    let mut random = Xorshift(0x9E37_79B9_7F4A_7C15);
    let base = patterned();
    for _ in 0..30 {
        let mut newest = base.clone();
        for _ in 0..=random.below(30) {
            let offset = random.below(WIDTH * HEIGHT * 2);
            newest.bytes_mut()[offset] ^= 1 + random.below(255) as u8;
        }
        assert_exact_cover(&base, &newest);
    }
}

#[test]
fn without_a_last_sent_frame_the_whole_screen_is_one_rect() {
    let full = rect(0, 0, 320, 480);
    assert_eq!(
        calculate_dirty_rects(None, &black()).collect::<Vec<_>>(),
        vec![full]
    );
    assert_eq!(
        calculate_dirty_rects(None, &patterned()).collect::<Vec<_>>(),
        vec![full]
    );
}

#[test]
fn a_frame_where_every_pixel_differs_is_also_one_whole_screen_rect() {
    let mut newest = black();
    fill_area(&mut newest, 0, 0, WIDTH, HEIGHT);
    assert_eq!(changed(&newest), vec![rect(0, 0, 320, 480)]);
}

#[test]
fn the_rects_stay_valid_when_the_frames_change_while_iterating() {
    let last = black();
    let mut newest = black();
    fill_area(&mut newest, 100, 100, 1, 1);
    let mut rects = calculate_dirty_rects(Some(&last), &newest);
    newest.bytes_mut().fill(0);
    assert_eq!(rects.next(), Some(rect(96, 96, 8, 8)));
    assert_eq!(rects.next(), None);
}

#[test]
fn comparing_two_full_frames_allocates_nothing() {
    let last = black();
    let mut newest = black();
    for row in 0..TILE_ROWS {
        for column in 0..TILE_COLUMNS {
            if (row + column) % 2 == 0 {
                fill_tile(&mut newest, column, row);
            }
        }
    }
    let mut rect_count = 0;
    let measured = allocation_counter::measure(|| {
        rect_count = calculate_dirty_rects(Some(&last), &newest).count();
    });
    assert_eq!(rect_count, 1_200);
    assert_eq!(measured.count_total, 0);
}

#[test]
fn a_full_redraw_allocates_nothing() {
    let newest = patterned();
    let mut rect_count = 0;
    let measured = allocation_counter::measure(|| {
        rect_count = calculate_dirty_rects(None, &newest).count();
    });
    assert_eq!(rect_count, 1);
    assert_eq!(measured.count_total, 0);
}

#[test]
fn a_one_pixel_change_in_a_landscape_frame_is_one_tile_at_the_rotated_place() {
    let before = Frame::new(Orientation::Landscape);
    let mut after = before.clone();
    after.set_pixel(17, 5, Rgb565::from_rgb(255, 255, 255));
    let mut last = NativeFrame::default();
    let mut newest = NativeFrame::default();
    rotate_to_native(&before, &mut last);
    rotate_to_native(&after, &mut newest);
    let rects: Vec<DirtyRect> = calculate_dirty_rects(Some(&last), &newest).collect();
    assert_eq!(rects, vec![rect(312, 16, 8, 8)]);
}

#[test]
fn dense_random_tile_patterns_are_covered_exactly() {
    let mut random = Xorshift(0xD1B5_4A32_D192_ED03);
    let base = black();
    for round in 0..100 {
        let mut newest = base.clone();
        let density = 1 + round % 9;
        for row in 0..TILE_ROWS {
            for column in 0..TILE_COLUMNS {
                if random.below(10) < density {
                    fill_tile(&mut newest, column, row);
                }
            }
        }
        assert_exact_cover(&base, &newest);
    }
}

#[test]
fn every_tile_changed_gives_one_whole_screen_rect_and_the_last_column_alone_works() {
    let mut newest = black();
    for row in 0..TILE_ROWS {
        fill_tile(&mut newest, TILE_COLUMNS - 1, row);
    }
    assert_eq!(changed(&newest), vec![tiles(39, 0, 1, 60)]);
}
