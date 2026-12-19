// What is said to the Screen, and what the Core knows about it.

use std::sync::Arc;

use crate::constants::screen::{
    COMMAND_PACKET_BYTES, DEFAULT_BRIGHTNESS_PERCENT, DISPLAY_BITMAP_CODE, HELLO_CODE,
    SCREEN_OFF_CODE, SCREEN_ON_CODE, SET_BRIGHTNESS_CODE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Hello = HELLO_CODE,
    ScreenOff = SCREEN_OFF_CODE,
    ScreenOn = SCREEN_ON_CODE,
    SetBrightness = SET_BRIGHTNESS_CODE,
    DisplayBitmap = DISPLAY_BITMAP_CODE,
}

/// The four values are raw packet fields, 10 bits each on the wire; SET_BRIGHTNESS carries its
/// level in `x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandPacket {
    pub command: Command,
    pub x: u16,
    pub y: u16,
    pub end_x: u16,
    pub end_y: u16,
}

/// Always 0 to 100 percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Brightness(u8);

impl Brightness {
    pub const DEFAULT: Brightness = Brightness(DEFAULT_BRIGHTNESS_PERCENT);

    pub fn from_percent(percent: u8) -> Result<Brightness, BrightnessOutOfRange> {
        if percent <= 100 {
            Ok(Brightness(percent))
        } else {
            Err(BrightnessOutOfRange { percent })
        }
    }

    pub fn percent(self) -> u8 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("brightness {percent} is not between 0 and 100")]
pub struct BrightnessOutOfRange {
    pub percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelloReply {
    Answered([u8; COMMAND_PACKET_BYTES]),
    Missing,
}

/// How far `send_frame` got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSendOutcome {
    Finished,
    Interrupted,
}

/// Where the Core stands with the Screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenStatus {
    /// No Screen answers; the Core keeps looking.
    Searching,
    /// Another program holds the Screen's port; the Core keeps trying and never touches that
    /// program.
    PortBusy {
        port_name: String,
    },
    Connected,
    /// Connected to the Simulated screen.
    Simulated,
}

/// How the Screen is made dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DarkScreenMethod {
    BacklightOff,
    BlackFill,
}

/// What happened to the Screen's USB cable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlugEvent {
    PluggedIn,
    Unplugged,
}

/// Called on a thread of the OS: it must return quickly and never block.
pub type PlugEventHandler = Arc<dyn Fn(PlugEvent) + Send + Sync>;
