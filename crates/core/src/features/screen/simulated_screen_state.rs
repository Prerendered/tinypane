// What the Screen does with the bytes it receives, without time, locks or a port.

use crate::constants::screen::{
    BYTES_PER_PIXEL, HELLO_REPLY, SCREEN_WIDTH, SIMULATED_POWER_ON_BYTE,
};
use crate::features::screen::command_packet::{
    CommandPacketError, calculate_pixel_byte_count, parse_area, parse_brightness_level,
    parse_command,
};
use crate::types::frame::{DirtyRect, NativeFrame};
use crate::types::screen::{Brightness, Command};

/// What the real Screen would have choked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolViolation {
    #[error(transparent)]
    InvalidCommand(#[from] CommandPacketError),
    #[error(
        "a write of {actual} bytes ran past the {remaining} pixel bytes the screen still expected"
    )]
    PixelOverrun { remaining: usize, actual: usize },
}

#[derive(Clone, Copy)]
enum Mode {
    Idle,
    ReceivingPixels {
        dirty_rect: DirtyRect,
        received: usize,
    },
    Desynced,
}

/// The Screen's memory. The counters are the exception: they belong to the test, so a
/// power-cycle keeps them.
pub struct SimulatedScreenState {
    mode: Mode,
    picture: NativeFrame,
    is_backlight_on: bool,
    brightness: Option<Brightness>,
    is_reply_waiting: bool,
    pixel_bytes_received: usize,
    protocol_violations: u32,
    last_violation: Option<ProtocolViolation>,
}

impl SimulatedScreenState {
    /// The Screen as it is at power-on.
    ///
    /// The backlight starts off so that a missing SCREEN_ON shows; that is a choice, not a known
    /// fact about the real Screen.
    pub(super) fn new() -> SimulatedScreenState {
        SimulatedScreenState {
            mode: Mode::Idle,
            picture: build_power_on_picture(),
            is_backlight_on: false,
            brightness: None,
            is_reply_waiting: false,
            pixel_bytes_received: 0,
            protocol_violations: 0,
            last_violation: None,
        }
    }

    /// Loses power and gets it back: everything is forgotten except the counters.
    pub(super) fn power_cycle(&mut self) {
        *self = SimulatedScreenState {
            pixel_bytes_received: self.pixel_bytes_received,
            protocol_violations: self.protocol_violations,
            last_violation: self.last_violation,
            ..SimulatedScreenState::new()
        };
    }

    /// Takes one USB write; a violation is counted, never returned, as on the real link.
    pub(super) fn apply_write(&mut self, bytes: &[u8]) {
        match self.mode {
            Mode::Desynced => {}
            Mode::Idle => {
                if let Err(violation) = self.apply_command(bytes) {
                    self.record_violation(violation);
                }
            }
            Mode::ReceivingPixels {
                dirty_rect,
                received,
            } => self.apply_pixels(bytes, dirty_rect, received),
        }
    }

    /// Fills `buffer` from the waiting reply; false when too few bytes wait, which drops them.
    pub(super) fn take_reply(&mut self, buffer: &mut [u8]) -> bool {
        let is_reply_waiting = std::mem::take(&mut self.is_reply_waiting);
        if !is_reply_waiting || buffer.len() > HELLO_REPLY.len() {
            return false;
        }
        let length = buffer.len();
        buffer.copy_from_slice(&HELLO_REPLY[..length]);
        true
    }

    /// The port closed: an unread reply is gone, the mode stays.
    pub(super) fn drop_reply(&mut self) {
        self.is_reply_waiting = false;
    }

    pub(super) fn pixel_bytes_received(&self) -> usize {
        self.pixel_bytes_received
    }

    pub(super) fn protocol_violations(&self) -> u32 {
        self.protocol_violations
    }

    pub(super) fn last_protocol_violation(&self) -> Option<ProtocolViolation> {
        self.last_violation
    }

    /// Does not bring back a desynced Screen.
    pub(super) fn reset_counters(&mut self) {
        self.pixel_bytes_received = 0;
        self.protocol_violations = 0;
        self.last_violation = None;
    }

    pub(super) fn brightness(&self) -> Option<Brightness> {
        self.brightness
    }

    pub(super) fn is_backlight_on(&self) -> bool {
        self.is_backlight_on
    }

    pub(super) fn picture(&self) -> NativeFrame {
        self.picture.clone()
    }

    fn apply_command(&mut self, bytes: &[u8]) -> Result<(), ProtocolViolation> {
        let packet = parse_command(bytes)?;
        match packet.command {
            Command::DisplayBitmap => {
                let dirty_rect = parse_area(packet)?;
                self.mode = Mode::ReceivingPixels {
                    dirty_rect,
                    received: 0,
                };
            }
            Command::SetBrightness => self.brightness = Some(parse_brightness_level(packet.x)?),
            Command::ScreenOn => self.is_backlight_on = true,
            Command::ScreenOff => self.is_backlight_on = false,
            Command::Hello => self.is_reply_waiting = true,
        }
        Ok(())
    }

    fn apply_pixels(&mut self, bytes: &[u8], dirty_rect: DirtyRect, received: usize) {
        let remaining = calculate_pixel_byte_count(dirty_rect) - received;
        if bytes.len() > remaining {
            self.record_violation(ProtocolViolation::PixelOverrun {
                remaining,
                actual: bytes.len(),
            });
            return;
        }
        self.draw(bytes, dirty_rect, received);
        self.pixel_bytes_received += bytes.len();
        self.mode = if bytes.len() == remaining {
            Mode::Idle
        } else {
            Mode::ReceivingPixels {
                dirty_rect,
                received: received + bytes.len(),
            }
        };
    }

    /// Writes `bytes` into the area row by row, from the byte `received` of its pixels.
    fn draw(&mut self, bytes: &[u8], dirty_rect: DirtyRect, received: usize) {
        let area_row_bytes = usize::from(dirty_rect.width) * BYTES_PER_PIXEL;
        let picture_row_bytes = usize::from(SCREEN_WIDTH) * BYTES_PER_PIXEL;
        let picture = self.picture.bytes_mut();
        let mut offset = received;
        let mut rest = bytes;
        while !rest.is_empty() {
            let row = offset / area_row_bytes;
            let column = offset % area_row_bytes;
            let length = rest.len().min(area_row_bytes - column);
            let start = (usize::from(dirty_rect.y) + row) * picture_row_bytes
                + usize::from(dirty_rect.x) * BYTES_PER_PIXEL
                + column;
            if let Some(target) = picture.get_mut(start..start + length) {
                target.copy_from_slice(&rest[..length]);
            }
            offset += length;
            rest = &rest[length..];
        }
    }

    fn record_violation(&mut self, violation: ProtocolViolation) {
        self.protocol_violations = self.protocol_violations.saturating_add(1);
        self.last_violation = Some(violation);
        self.mode = Mode::Desynced;
    }
}

fn build_power_on_picture() -> NativeFrame {
    let mut picture = NativeFrame::default();
    picture.bytes_mut().fill(SIMULATED_POWER_ON_BYTE);
    picture
}
