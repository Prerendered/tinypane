// Draws on a revision A Screen by sending its Commands.

use crate::constants::screen::{HELLO_REPLY, HELLO_REPLY_TIMEOUT, PIXEL_CHUNK_BYTES};
use crate::features::screen::command_packet::{
    build_command, calculate_brightness_level, calculate_pixel_byte_count, is_inside_screen,
    pack_command,
};
use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::types::frame::DirtyRect;
use crate::types::screen::{Brightness, Command, CommandPacket, HelloReply};

#[derive(Debug, Clone, Copy, Default)]
pub struct RevisionADriver;

/// Writes the Command, then `pixels` in writes of `PIXEL_CHUNK_BYTES`.
///
/// Checks nothing: a wrong area or length leaves the Screen out of step. Use
/// `ScreenDriver::draw_dirty_rect`, which checks both first.
pub fn draw_dirty_rect(
    transport: &mut dyn ScreenTransport,
    dirty_rect: DirtyRect,
    pixels: &[u8],
) -> Result<(), ScreenTransportError> {
    transport.write_packet(&build_command(Command::DisplayBitmap, dirty_rect))?;
    for pixel_chunk in pixels.chunks(PIXEL_CHUNK_BYTES) {
        transport.write_packet(pixel_chunk)?;
    }
    Ok(())
}

fn send_plain_command(
    transport: &mut dyn ScreenTransport,
    command: Command,
    x: u16,
) -> Result<(), ScreenDriverError> {
    let packet = CommandPacket {
        command,
        x,
        y: 0,
        end_x: 0,
        end_y: 0,
    };
    transport.write_packet(&pack_command(packet))?;
    Ok(())
}

impl ScreenDriver for RevisionADriver {
    fn send_hello(
        &self,
        transport: &mut dyn ScreenTransport,
    ) -> Result<HelloReply, ScreenDriverError> {
        send_plain_command(transport, Command::Hello, 0)?;
        let mut reply = [0; HELLO_REPLY.len()];
        match transport.read_reply(&mut reply, HELLO_REPLY_TIMEOUT) {
            Ok(()) => {
                if reply != HELLO_REPLY {
                    tracing::warn!(?reply, "the screen answered HELLO with unexpected bytes");
                }
                Ok(HelloReply::Answered(reply))
            }
            Err(error @ ScreenTransportError::TimedOut { .. }) => {
                tracing::info!(%error, "the screen did not answer HELLO; going on");
                Ok(HelloReply::Missing)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn set_brightness(
        &self,
        transport: &mut dyn ScreenTransport,
        brightness: Brightness,
    ) -> Result<(), ScreenDriverError> {
        let level = u16::from(calculate_brightness_level(brightness));
        send_plain_command(transport, Command::SetBrightness, level)
    }

    fn turn_screen_on(&self, transport: &mut dyn ScreenTransport) -> Result<(), ScreenDriverError> {
        send_plain_command(transport, Command::ScreenOn, 0)
    }

    fn turn_screen_off(
        &self,
        transport: &mut dyn ScreenTransport,
    ) -> Result<(), ScreenDriverError> {
        send_plain_command(transport, Command::ScreenOff, 0)
    }

    fn draw_dirty_rect(
        &self,
        transport: &mut dyn ScreenTransport,
        dirty_rect: DirtyRect,
        pixels: &[u8],
    ) -> Result<(), ScreenDriverError> {
        if !is_inside_screen(dirty_rect) {
            return Err(ScreenDriverError::AreaOutsideScreen { dirty_rect });
        }
        let expected = calculate_pixel_byte_count(dirty_rect);
        if pixels.len() != expected {
            return Err(ScreenDriverError::WrongPixelByteCount {
                expected,
                actual: pixels.len(),
            });
        }
        draw_dirty_rect(transport, dirty_rect, pixels)?;
        Ok(())
    }
}
