// Packs and parses the 6-byte Commands, so each protocol rule exists once for both ends.

use crate::constants::screen::{
    BYTES_PER_PIXEL, COMMAND_PACKET_BYTES, DARKEST_BRIGHTNESS_LEVEL, DISPLAY_BITMAP_CODE,
    END_CORNER_OFFSET, HELLO_CODE, SCREEN_HEIGHT, SCREEN_OFF_CODE, SCREEN_ON_CODE, SCREEN_WIDTH,
    SET_BRIGHTNESS_CODE,
};
use crate::types::frame::DirtyRect;
use crate::types::screen::{Brightness, Command, CommandPacket};

const FIELD_MASK: u16 = 0x3FF;
const CODE_INDEX: usize = COMMAND_PACKET_BYTES - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandPacketError {
    #[error("a command is {COMMAND_PACKET_BYTES} bytes, got {actual}")]
    WrongLength { actual: usize },
    #[error("{code} is not a command code")]
    UnknownCommand { code: u8 },
    #[error("a HELLO command is {COMMAND_PACKET_BYTES} bytes of {HELLO_CODE}")]
    MalformedHello,
    #[error("the area ({x}, {y}) to ({end_x}, {end_y}) is empty or reaches outside the screen")]
    AreaOutsideScreen {
        x: u16,
        y: u16,
        end_x: u16,
        end_y: u16,
    },
    #[error("{level} is not a brightness level")]
    BrightnessLevelOutOfRange { level: u16 },
}

/// A HELLO gives six code bytes whatever the fields hold; fields are cut to 10 bits.
pub fn pack_command(packet: CommandPacket) -> [u8; COMMAND_PACKET_BYTES] {
    if packet.command == Command::Hello {
        return [HELLO_CODE; COMMAND_PACKET_BYTES];
    }
    let x = packet.x & FIELD_MASK;
    let y = packet.y & FIELD_MASK;
    let end_x = packet.end_x & FIELD_MASK;
    let end_y = packet.end_y & FIELD_MASK;
    [
        (x >> 2) as u8,
        (((x & 0b11) << 6) | (y >> 4)) as u8,
        (((y & 0b1111) << 4) | (end_x >> 6)) as u8,
        (((end_x & 0b11_1111) << 2) | (end_y >> 8)) as u8,
        (end_y & 0xFF) as u8,
        packet.command as u8,
    ]
}

/// The exact inverse of `pack_command`; a HELLO gives zero fields.
pub fn parse_command(bytes: &[u8]) -> Result<CommandPacket, CommandPacketError> {
    if bytes.len() != COMMAND_PACKET_BYTES {
        return Err(CommandPacketError::WrongLength {
            actual: bytes.len(),
        });
    }
    let code = bytes[CODE_INDEX];
    let command = match code {
        HELLO_CODE => Command::Hello,
        SCREEN_OFF_CODE => Command::ScreenOff,
        SCREEN_ON_CODE => Command::ScreenOn,
        SET_BRIGHTNESS_CODE => Command::SetBrightness,
        DISPLAY_BITMAP_CODE => Command::DisplayBitmap,
        _ => return Err(CommandPacketError::UnknownCommand { code }),
    };
    if command == Command::Hello {
        if bytes.iter().all(|byte| *byte == HELLO_CODE) {
            return Ok(CommandPacket {
                command,
                x: 0,
                y: 0,
                end_x: 0,
                end_y: 0,
            });
        }
        return Err(CommandPacketError::MalformedHello);
    }
    let [b0, b1, b2, b3, b4] = [bytes[0], bytes[1], bytes[2], bytes[3], bytes[4]].map(u16::from);
    Ok(CommandPacket {
        command,
        x: (b0 << 2) | (b1 >> 6),
        y: ((b1 & 0b11_1111) << 4) | (b2 >> 4),
        end_x: ((b2 & 0b1111) << 6) | (b3 >> 2),
        end_y: ((b3 & 0b11) << 8) | b4,
    })
}

/// Applies `END_CORNER_OFFSET`, then packs; saturating, so it cannot panic.
pub fn build_command(command: Command, dirty_rect: DirtyRect) -> [u8; COMMAND_PACKET_BYTES] {
    pack_command(CommandPacket {
        command,
        x: dirty_rect.x,
        y: dirty_rect.y,
        end_x: dirty_rect
            .x
            .saturating_add(dirty_rect.width)
            .saturating_sub(END_CORNER_OFFSET),
        end_y: dirty_rect
            .y
            .saturating_add(dirty_rect.height)
            .saturating_sub(END_CORNER_OFFSET),
    })
}

/// Undoes `END_CORNER_OFFSET`; meaningful for `DisplayBitmap` only.
pub fn parse_area(packet: CommandPacket) -> Result<DirtyRect, CommandPacketError> {
    let outside = CommandPacketError::AreaOutsideScreen {
        x: packet.x,
        y: packet.y,
        end_x: packet.end_x,
        end_y: packet.end_y,
    };
    let width = packet
        .end_x
        .saturating_add(END_CORNER_OFFSET)
        .checked_sub(packet.x)
        .ok_or(outside)?;
    let height = packet
        .end_y
        .saturating_add(END_CORNER_OFFSET)
        .checked_sub(packet.y)
        .ok_or(outside)?;
    let dirty_rect = DirtyRect {
        x: packet.x,
        y: packet.y,
        width,
        height,
    };
    if is_inside_screen(dirty_rect) {
        Ok(dirty_rect)
    } else {
        Err(outside)
    }
}

/// Not empty and within the Screen; saturating.
pub fn is_inside_screen(dirty_rect: DirtyRect) -> bool {
    dirty_rect.width > 0
        && dirty_rect.height > 0
        && dirty_rect.x.saturating_add(dirty_rect.width) <= SCREEN_WIDTH
        && dirty_rect.y.saturating_add(dirty_rect.height) <= SCREEN_HEIGHT
}

pub fn calculate_pixel_byte_count(dirty_rect: DirtyRect) -> usize {
    usize::from(dirty_rect.width) * usize::from(dirty_rect.height) * BYTES_PER_PIXEL
}

/// Rounds to the nearest level: 0 gives the darkest, 100 the brightest (level 0).
pub fn calculate_brightness_level(brightness: Brightness) -> u8 {
    let darkest = u16::from(DARKEST_BRIGHTNESS_LEVEL);
    let lit = (u16::from(brightness.percent()) * darkest + 50) / 100;
    (darkest - lit) as u8
}

pub fn parse_brightness_level(level: u16) -> Result<Brightness, CommandPacketError> {
    let darkest = u16::from(DARKEST_BRIGHTNESS_LEVEL);
    let out_of_range = CommandPacketError::BrightnessLevelOutOfRange { level };
    let lit = darkest.checked_sub(level).ok_or(out_of_range)?;
    let percent = (lit * 100 + darkest / 2) / darkest;
    Brightness::from_percent(percent as u8).map_err(|_| out_of_range)
}
