// A Screen transport that records each write and fails on request.

use std::io;
use std::time::Duration;

use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};

/// The port name every error of this transport carries.
pub const RECORDING_PORT_NAME: &str = "COM7";

/// Keeps every write as its own `Vec<u8>` and every read timeout, and never opens a port.
///
/// A read with no reply set is silent: it fails with `TimedOut`. A write that is set to fail is
/// still recorded in `writes`, as the last entry, so a test can see that nothing was tried after it.
#[derive(Debug, Default)]
pub struct RecordingTransport {
    pub writes: Vec<Vec<u8>>,
    pub read_timeouts: Vec<Duration>,
    reply: Option<Vec<u8>>,
    failing_write_number: Option<usize>,
    is_read_failing: bool,
}

impl RecordingTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every read answer with these bytes.
    pub fn answering(mut self, bytes: &[u8]) -> Self {
        self.reply = Some(bytes.to_vec());
        self
    }

    /// Makes the `write_number`th write (counted from 1) fail with `Disconnected`.
    pub fn failing_at_write(mut self, write_number: usize) -> Self {
        self.failing_write_number = Some(write_number);
        self
    }

    /// Makes every read fail with `Disconnected`.
    pub fn failing_at_read(mut self) -> Self {
        self.is_read_failing = true;
        self
    }

    fn disconnected() -> ScreenTransportError {
        ScreenTransportError::Disconnected {
            port_name: RECORDING_PORT_NAME.to_string(),
            source: io::Error::from(io::ErrorKind::BrokenPipe),
        }
    }
}

impl ScreenTransport for RecordingTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        self.writes.push(bytes.to_vec());
        if self.failing_write_number == Some(self.writes.len()) {
            return Err(Self::disconnected());
        }
        Ok(())
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.read_timeouts.push(timeout);
        if self.is_read_failing {
            return Err(Self::disconnected());
        }
        match &self.reply {
            Some(bytes) => {
                let length = buffer.len().min(bytes.len());
                buffer[..length].copy_from_slice(&bytes[..length]);
                Ok(())
            }
            None => Err(ScreenTransportError::TimedOut {
                port_name: RECORDING_PORT_NAME.to_string(),
                timeout,
            }),
        }
    }
}
