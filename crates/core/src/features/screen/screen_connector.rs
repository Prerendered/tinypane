// Gives the screen thread its transport, from the real or the Simulated screen.

use crate::constants::screen::{SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID};
use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::features::screen::serial_transport::{SerialTransport, SystemSerialPorts};
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::platform::PlugWatch;
use crate::types::screen::{Brightness, HelloReply, PlugEventHandler, ScreenStatus};

/// Where the screen thread gets its transport. One call is one attempt.
pub trait ScreenConnector: Send {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError>;

    /// The status while a transport of this connector works.
    fn connected_status(&self) -> ScreenStatus {
        ScreenStatus::Connected
    }

    /// Reports every plug-in and unplug until the returned value is dropped; `None` when there is
    /// nothing to hold on to.
    fn watch_plug_events(&self, handler: PlugEventHandler) -> std::io::Result<Option<PlugWatch>> {
        let _ = handler;
        Ok(None)
    }
}

/// Opens the real Screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct SerialConnector;

impl ScreenConnector for SerialConnector {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        Ok(Box::new(SerialTransport::connect(&SystemSerialPorts)?))
    }

    fn watch_plug_events(&self, handler: PlugEventHandler) -> std::io::Result<Option<PlugWatch>> {
        PlugWatch::start(SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID, handler).map(Some)
    }
}

impl ScreenConnector for SimulatedScreen {
    // Not named `connect`: the Simulated screen already has a method of that name.
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        Ok(Box::new(self.connect()?))
    }

    fn connected_status(&self) -> ScreenStatus {
        ScreenStatus::Simulated
    }

    fn watch_plug_events(&self, handler: PlugEventHandler) -> std::io::Result<Option<PlugWatch>> {
        self.set_plug_event_handler(handler);
        Ok(None)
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
