// Gives the screen thread its transport, from the real or the Simulated screen.

use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::features::screen::serial_transport::{SerialTransport, SystemSerialPorts};
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::types::screen::{Brightness, HelloReply};

/// Where the screen thread gets its transport. One call is one attempt.
pub trait ScreenConnector: Send {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError>;
}

/// Opens the real Screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct SerialConnector;

impl ScreenConnector for SerialConnector {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        Ok(Box::new(SerialTransport::connect(&SystemSerialPorts)?))
    }
}

impl ScreenConnector for SimulatedScreen {
    // Not named `connect`: the Simulated screen already has a method of that name.
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        Ok(Box::new(self.connect()?))
    }
}

/// HELLO, then on, then Brightness: the order the Bring-up test used on a real Screen.
///
/// A missing HELLO reply is not an error; the driver logs it.
pub fn prepare_screen(
    driver: &dyn ScreenDriver,
    transport: &mut dyn ScreenTransport,
    brightness: Brightness,
) -> Result<HelloReply, ScreenDriverError> {
    let reply = driver.send_hello(transport)?;
    driver.turn_screen_on(transport)?;
    driver.set_brightness(transport, brightness)?;
    Ok(reply)
}
