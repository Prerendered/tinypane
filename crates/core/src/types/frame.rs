// Full-screen pictures in the Screen's own pixel format, and the areas of them that are sent.

use crate::constants::frame::FULL_FRAME_BYTES;
use crate::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::types::layout::Orientation;

/// One pixel's colour, as the bytes the Screen receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb565([u8; BYTES_PER_PIXEL]);

impl Rgb565 {
    /// The only conversion from a colour to a pixel.
    ///
    /// UNCONFIRMED: red in the top bits and the low byte first (`docs/screen-protocol.md`, row
    /// 11). The low bits of each colour are cut, not rounded, so black and white stay exact.
    pub const fn from_rgb(red: u8, green: u8, blue: u8) -> Rgb565 {
        let red_bits = (red as u16 >> 3) << 11;
        let green_bits = (green as u16 >> 2) << 5;
        let blue_bits = blue as u16 >> 3;
        Rgb565((red_bits | green_bits | blue_bits).to_le_bytes())
    }

    /// A pixel read back from a Frame; nothing is converted.
    pub const fn from_bytes(bytes: [u8; BYTES_PER_PIXEL]) -> Rgb565 {
        Rgb565(bytes)
    }

    pub const fn to_bytes(self) -> [u8; BYTES_PER_PIXEL] {
        self.0
    }

    /// Red, green and blue with 8 bits each; undoes `from_rgb`.
    ///
    /// The top bits are repeated in the low ones, so black and white stay exact; the Editor's
    /// Preview must expand the same way. UNCONFIRMED like `from_rgb`: a corrected colour or byte
    /// order changes both together.
    pub const fn to_rgb(self) -> [u8; 3] {
        let bits = u16::from_le_bytes(self.0);
        let red = (bits >> 11) as u8;
        let green = ((bits >> 5) & 0b11_1111) as u8;
        let blue = (bits & 0b1_1111) as u8;
        [
            (red << 3) | (red >> 2),
            (green << 2) | (green >> 4),
            (blue << 3) | (blue >> 2),
        ]
    }
}

/// A full-screen picture in the user's Orientation.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    orientation: Orientation,
    pixels: Box<[u8]>,
}

impl Frame {
    /// An all-black Frame.
    pub fn new(orientation: Orientation) -> Frame {
        Frame {
            orientation,
            pixels: build_black_pixels(),
        }
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub fn width(&self) -> u16 {
        match self.orientation {
            Orientation::Portrait => SCREEN_WIDTH,
            Orientation::Landscape => SCREEN_HEIGHT,
        }
    }

    pub fn height(&self) -> u16 {
        match self.orientation {
            Orientation::Portrait => SCREEN_HEIGHT,
            Orientation::Landscape => SCREEN_WIDTH,
        }
    }

    /// Row by row, top to bottom, left to right; pixel (x, y) starts at `(y × width + x) × 2`.
    pub fn bytes(&self) -> &[u8] {
        &self.pixels
    }

    /// A pixel outside the Frame is ignored, so drawing clips at the edge.
    pub fn set_pixel(&mut self, x: u16, y: u16, colour: Rgb565) {
        if x >= self.width() || y >= self.height() {
            return;
        }
        let start = (usize::from(y) * usize::from(self.width()) + usize::from(x)) * BYTES_PER_PIXEL;
        self.pixels[start..start + BYTES_PER_PIXEL].copy_from_slice(&colour.to_bytes());
    }
}

/// A Frame rotated to the Screen's native portrait, as it is sent.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeFrame {
    pixels: Box<[u8]>,
}

impl NativeFrame {
    /// Laid out like a portrait Frame.
    pub fn bytes(&self) -> &[u8] {
        &self.pixels
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }
}

impl Default for NativeFrame {
    /// All black.
    fn default() -> NativeFrame {
        NativeFrame {
            pixels: build_black_pixels(),
        }
    }
}

/// An area in native pixels: top-left corner plus size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

fn build_black_pixels() -> Box<[u8]> {
    vec![0; FULL_FRAME_BYTES].into_boxed_slice()
}
