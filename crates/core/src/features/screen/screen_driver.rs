// What the Core can ask of a Screen, whatever its hardware revision.

use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::types::frame::DirtyRect;
use crate::types::screen::{Brightness, HelloReply};

pub trait ScreenDriver: Send {
    fn send_hello(
        &self,
        transport: &mut dyn ScreenTransport,
    ) -> Result<HelloReply, ScreenDriverError>;

    fn set_brightness(
        &self,
        transport: &mut dyn ScreenTransport,
        brightness: Brightness,
    ) -> Result<(), ScreenDriverError>;

    fn turn_screen_on(&self, transport: &mut dyn ScreenTransport) -> Result<(), ScreenDriverError>;

    fn turn_screen_off(&self, transport: &mut dyn ScreenTransport)
    -> Result<(), ScreenDriverError>;

    /// `pixels` are RGB565 in the Screen's byte order, row by row.
    fn draw_dirty_rect(
        &self,
        transport: &mut dyn ScreenTransport,
        dirty_rect: DirtyRect,
        pixels: &[u8],
    ) -> Result<(), ScreenDriverError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ScreenDriverError {
    #[error("the area {dirty_rect:?} is empty or reaches outside the screen")]
    AreaOutsideScreen { dirty_rect: DirtyRect },
    #[error("expected {expected} pixel bytes, got {actual}")]
    WrongPixelByteCount { expected: usize, actual: usize },
    #[error(transparent)]
    Transport(#[from] ScreenTransportError),
}
