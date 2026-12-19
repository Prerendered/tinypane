// Draws until the cable is pulled, to see how an unplug shows.

use std::time::{Duration, Instant};

use crate::constants::bring_up_test::{BLUE, FULL_SCREEN, GREEN};
use crate::constants::screen::PIXEL_CHUNK_BYTES;
use crate::features::screen::bring_up_pictures::build_solid_pixels;
use crate::features::screen::command_packet::build_command;
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::types::screen::Command;

#[derive(Debug)]
pub enum UnplugOutcome {
    Noticed {
        error: ScreenTransportError,
        /// The failed write alone.
        last_write_time: Duration,
    },
    NotUnplugged,
}

/// Green and blue fills in turn. It stops only after a whole picture, so `NotUnplugged` leaves
/// a healthy Screen; ending a hung write is the job of `TimeLimitedTransport`.
pub fn draw_until_unplugged(
    transport: &mut dyn ScreenTransport,
    wait_limit: Duration,
) -> UnplugOutcome {
    let started = Instant::now();
    let pictures = [GREEN, BLUE].map(|colour| build_solid_pixels(colour, FULL_SCREEN));
    let command = build_command(Command::DisplayBitmap, FULL_SCREEN);
    for pixels in pictures.iter().cycle() {
        let writes = std::iter::once(command.as_slice()).chain(pixels.chunks(PIXEL_CHUNK_BYTES));
        for bytes in writes {
            let write_started = Instant::now();
            if let Err(error) = transport.write_packet(bytes) {
                return UnplugOutcome::Noticed {
                    error,
                    last_write_time: write_started.elapsed(),
                };
            }
        }
        if started.elapsed() >= wait_limit {
            break;
        }
    }
    UnplugOutcome::NotUnplugged
}
