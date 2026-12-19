// The byte-level link to a Screen, the same for the real and the Simulated one.

use std::time::Duration;

pub trait ScreenTransport: Send {
    /// Sends `bytes` as one USB write. A command packet must be a call of its own:
    /// the screen reads one command per write and drops whatever follows it.
    ///
    /// `Ok` means all of `bytes` was written; a short write or one that hangs is `Disconnected`.
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError>;

    /// Fills the whole `buffer`, or fails with `TimedOut` and drops what did arrive.
    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ScreenTransportError {
    #[error("no screen with usb id {vendor_id:04x}:{product_id:04x} is connected")]
    NotFound { vendor_id: u16, product_id: u16 },
    #[error("{port_name} is held by another program")]
    PortBusy { port_name: String },
    #[error("the screen stopped answering on {port_name}")]
    Disconnected {
        port_name: String,
        #[source]
        source: std::io::Error,
    },
    /// Only a read returns this, and the port is still usable.
    #[error("no reply on {port_name} within {timeout:?}")]
    TimedOut {
        port_name: String,
        timeout: Duration,
    },
}
