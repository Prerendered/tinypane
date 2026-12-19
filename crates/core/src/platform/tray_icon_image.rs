// Draws the two Tray icons from a table of rectangles.

use crate::constants::tray::{
    ICON_BITS_PER_PIXEL, ICON_HEADER_BYTES, ICON_MASK_LEFTMOST_PIXEL,
    ICON_MASK_ROW_ALIGNMENT_BYTES, ICON_OPAQUE_ALPHA, ICON_PLANES, ICON_TRANSPARENT_PIXEL,
    TRAY_ICON_FILL_NORMAL, TRAY_ICON_FILL_PROBLEM, TRAY_ICON_HALO, TRAY_ICON_SHAPES,
};
use crate::types::tray::{PixelRect, TrayIconImage, TrayIconShape, TrayIconVariant};

/// The smallest shape that is at least `wanted_size`, else the largest.
pub fn draw_tray_icon(variant: TrayIconVariant, wanted_size: usize) -> TrayIconImage {
    let shape = TRAY_ICON_SHAPES
        .iter()
        .find(|shape| shape.size >= wanted_size)
        .unwrap_or(&TRAY_ICON_SHAPES[TRAY_ICON_SHAPES.len() - 1]);
    let fill = build_pixel(match variant {
        TrayIconVariant::Normal => TRAY_ICON_FILL_NORMAL,
        TrayIconVariant::Problem => TRAY_ICON_FILL_PROBLEM,
    });
    let halo = build_pixel(TRAY_ICON_HALO);
    let mut pixels = Vec::with_capacity(shape.size * shape.size);
    for y in 0..shape.size {
        for x in 0..shape.size {
            pixels.push(pick_pixel(shape, variant, x, y, fill, halo));
        }
    }
    TrayIconImage {
        size: shape.size,
        pixels,
    }
}

/// Windows keeps an icon as a header, its colour rows and a 1-bit mask, bottom row first.
pub fn build_icon_resource(image: &TrayIconImage) -> Vec<u8> {
    let size = image.size;
    let pixels_per_mask_byte = u8::BITS as usize;
    let mask_row_bytes = size
        .div_ceil(pixels_per_mask_byte)
        .next_multiple_of(ICON_MASK_ROW_ALIGNMENT_BYTES);
    let mut bytes = Vec::with_capacity(
        ICON_HEADER_BYTES as usize + size_of_val(image.pixels.as_slice()) + mask_row_bytes * size,
    );
    bytes.extend_from_slice(&ICON_HEADER_BYTES.to_le_bytes());
    bytes.extend_from_slice(&(size as i32).to_le_bytes());
    // The height counts the colour rows and the mask rows.
    bytes.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    bytes.extend_from_slice(&ICON_PLANES.to_le_bytes());
    bytes.extend_from_slice(&ICON_BITS_PER_PIXEL.to_le_bytes());
    bytes.resize(ICON_HEADER_BYTES as usize, 0);
    for row in image.pixels.chunks(size).rev() {
        for pixel in row {
            bytes.extend_from_slice(pixel);
        }
    }
    for row in image.pixels.chunks(size).rev() {
        let mut mask = vec![0u8; mask_row_bytes];
        for (column, &[_, _, _, alpha]) in row.iter().enumerate() {
            if alpha == 0 {
                mask[column / pixels_per_mask_byte] |=
                    ICON_MASK_LEFTMOST_PIXEL >> (column % pixels_per_mask_byte);
            }
        }
        bytes.extend_from_slice(&mask);
    }
    bytes
}

fn build_pixel([red, green, blue]: [u8; 3]) -> [u8; 4] {
    [blue, green, red, ICON_OPAQUE_ALPHA]
}

fn pick_pixel(
    shape: &TrayIconShape,
    variant: TrayIconVariant,
    x: usize,
    y: usize,
    fill: [u8; 4],
    halo: [u8; 4],
) -> [u8; 4] {
    let is_in_mark = match variant {
        TrayIconVariant::Normal => is_in_rect(&shape.line, x, y),
        TrayIconVariant::Problem => {
            is_in_rect(&shape.exclamation_bar, x, y) || is_in_rect(&shape.exclamation_dot, x, y)
        }
    };
    if is_in_mark {
        return halo;
    }
    if is_in_rounded_rect(&shape.panel, shape.corner_radius, x, y) {
        return fill;
    }
    let grown = PixelRect {
        x: shape.panel.x.saturating_sub(shape.halo_width),
        y: shape.panel.y.saturating_sub(shape.halo_width),
        width: shape.panel.width + 2 * shape.halo_width,
        height: shape.panel.height + 2 * shape.halo_width,
    };
    if is_in_rounded_rect(&grown, shape.corner_radius + shape.halo_width, x, y) {
        return halo;
    }
    ICON_TRANSPARENT_PIXEL
}

fn is_in_rect(rect: &PixelRect, x: usize, y: usize) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

/// Whole numbers only, so every machine draws the same pixels: in a corner square of side
/// `radius`, a pixel is inside when its centre is within `radius` of the square's inner corner.
fn is_in_rounded_rect(rect: &PixelRect, radius: usize, x: usize, y: usize) -> bool {
    if !is_in_rect(rect, x, y) {
        return false;
    }
    let from_left = x - rect.x;
    let from_right = rect.x + rect.width - 1 - x;
    let from_top = y - rect.y;
    let from_bottom = rect.y + rect.height - 1 - y;
    let across = from_left.min(from_right);
    let down = from_top.min(from_bottom);
    if across >= radius || down >= radius {
        return true;
    }
    let across_offset = 2 * (radius - across) - 1;
    let down_offset = 2 * (radius - down) - 1;
    across_offset * across_offset + down_offset * down_offset <= 4 * radius * radius
}
