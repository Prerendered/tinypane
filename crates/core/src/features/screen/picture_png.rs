// Saves what the Screen shows in a format every image viewer opens.

use png::{BitDepth, ColorType, Encoder, EncodingError};

use crate::constants::screen::{BYTES_PER_PIXEL, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::types::frame::{NativeFrame, Rgb565};

/// The picture as a PNG file's bytes, expanded the way the Editor's Preview expands it.
pub fn encode_picture_png(picture: &NativeFrame) -> Result<Vec<u8>, EncodingError> {
    let rgb: Vec<u8> = picture
        .bytes()
        .as_chunks::<BYTES_PER_PIXEL>()
        .0
        .iter()
        .flat_map(|pixel| Rgb565::from_bytes(*pixel).to_rgb())
        .collect();
    let mut file_bytes = Vec::new();
    let mut encoder = Encoder::new(
        &mut file_bytes,
        u32::from(SCREEN_WIDTH),
        u32::from(SCREEN_HEIGHT),
    );
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(file_bytes)
}
