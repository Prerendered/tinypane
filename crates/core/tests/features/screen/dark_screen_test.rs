// Covers the commands that make the Screen Dark, with either method.

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::features::screen::command_packet::parse_command;
use tinypane_core::features::screen::dark_screen::turn_dark;
use tinypane_core::features::screen::frame_sender::{LastSentFrame, send_frame};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use tinypane_core::features::screen::screen_transport::ScreenTransport;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::frame::{Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, Command, DarkScreenMethod};

use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::recording_transport::RecordingTransport;

const BYTES_OF_ONE_TILE: usize = 128;

fn colour() -> Rgb565 {
    Rgb565::from_rgb(200, 100, 50)
}

fn bright_native_frame() -> NativeFrame {
    let mut frame = Frame::new(Orientation::Portrait);
    fill_frame_area(&mut frame, 0, 0, SCREEN_WIDTH, SCREEN_HEIGHT, colour());
    build_native_frame(&frame)
}

/// Black except for one Tile.
fn native_frame_with_one_tile() -> NativeFrame {
    let mut frame = Frame::new(Orientation::Portrait);
    fill_frame_area(&mut frame, 16, 24, 8, 8, colour());
    build_native_frame(&frame)
}

fn is_all_black(picture: &NativeFrame) -> bool {
    picture.bytes().iter().all(|byte| *byte == 0)
}

fn commands_of(transport: &RecordingTransport) -> Vec<Command> {
    transport
        .writes
        .iter()
        .filter_map(|write| parse_command(write).ok())
        .map(|packet| packet.command)
        .collect()
}

/// A Simulated screen that is on, with `shown` drawn on it and known to the Core.
struct LitScreen {
    screen: SimulatedScreen,
    transport: Box<dyn ScreenTransport>,
    last_sent: LastSentFrame,
    pixels: Vec<u8>,
}

fn light_with(shown: &NativeFrame) -> LitScreen {
    let screen = SimulatedScreen::new();
    let mut transport: Box<dyn ScreenTransport> = Box::new(screen.connect().unwrap());
    let driver = RevisionADriver;
    driver.send_hello(&mut *transport).unwrap();
    driver.turn_screen_on(&mut *transport).unwrap();
    driver
        .set_brightness(&mut *transport, Brightness::DEFAULT)
        .unwrap();
    let mut last_sent = LastSentFrame::new();
    let mut pixels = Vec::new();
    send_frame(
        &driver,
        &mut *transport,
        &mut last_sent,
        shown,
        &mut pixels,
        || false,
    )
    .unwrap();
    assert!(screen.picture() == *shown);
    assert!(screen.is_backlight_on());
    screen.reset_counters();
    LitScreen {
        screen,
        transport,
        last_sent,
        pixels,
    }
}

fn turn_dark_with(lit: &mut LitScreen, method: DarkScreenMethod) -> Result<(), ScreenDriverError> {
    turn_dark(
        &RevisionADriver,
        &mut *lit.transport,
        method,
        &mut lit.last_sent,
        &mut lit.pixels,
    )
}

#[test]
fn the_backlight_method_writes_exactly_one_command_and_it_is_screen_off() {
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();

    turn_dark(
        &RevisionADriver,
        &mut transport,
        DarkScreenMethod::BacklightOff,
        &mut last_sent,
        &mut Vec::new(),
    )
    .unwrap();

    assert_eq!(transport.writes.len(), 1);
    assert_eq!(commands_of(&transport), [Command::ScreenOff]);
}

#[test]
fn the_backlight_method_switches_the_backlight_off_and_sends_no_pixel() {
    let mut lit = light_with(&bright_native_frame());

    turn_dark_with(&mut lit, DarkScreenMethod::BacklightOff).unwrap();

    assert!(!lit.screen.is_backlight_on());
    assert_eq!(lit.screen.pixel_bytes_received(), 0);
    assert!(lit.screen.picture() == bright_native_frame());
    assert_eq!(lit.screen.protocol_violations(), 0);
}

#[test]
fn the_black_fill_makes_every_pixel_black_and_leaves_the_backlight_on() {
    let mut lit = light_with(&bright_native_frame());

    turn_dark_with(&mut lit, DarkScreenMethod::BlackFill).unwrap();

    assert!(is_all_black(&lit.screen.picture()));
    assert!(
        lit.screen.is_backlight_on(),
        "the fill must not send SCREEN_OFF"
    );
    assert_eq!(lit.screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(lit.screen.protocol_violations(), 0);
}

#[test]
fn the_black_fill_sends_draw_commands_only_and_no_screen_off() {
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();

    turn_dark(
        &RevisionADriver,
        &mut transport,
        DarkScreenMethod::BlackFill,
        &mut last_sent,
        &mut Vec::new(),
    )
    .unwrap();

    let commands = commands_of(&transport);
    assert!(!commands.is_empty());
    assert!(
        commands
            .iter()
            .all(|command| *command == Command::DisplayBitmap),
        "{commands:?}"
    );
}

#[test]
fn the_black_fill_on_a_screen_black_except_one_tile_sends_that_tile_only() {
    let mut lit = light_with(&native_frame_with_one_tile());

    turn_dark_with(&mut lit, DarkScreenMethod::BlackFill).unwrap();

    assert_eq!(lit.screen.pixel_bytes_received(), BYTES_OF_ONE_TILE);
    assert!(is_all_black(&lit.screen.picture()));
    assert_eq!(lit.screen.protocol_violations(), 0);
}

#[test]
fn the_black_fill_on_a_screen_known_to_be_black_sends_nothing() {
    let mut lit = light_with(&NativeFrame::default());

    turn_dark_with(&mut lit, DarkScreenMethod::BlackFill).unwrap();

    assert_eq!(lit.screen.pixel_bytes_received(), 0);
    assert!(is_all_black(&lit.screen.picture()));
}

#[test]
fn a_write_error_comes_back_for_the_backlight_method() {
    let mut transport = RecordingTransport::new().failing_at_write(1);
    let mut last_sent = LastSentFrame::new();

    let result = turn_dark(
        &RevisionADriver,
        &mut transport,
        DarkScreenMethod::BacklightOff,
        &mut last_sent,
        &mut Vec::new(),
    );

    assert!(matches!(result, Err(ScreenDriverError::Transport(_))));
}

#[test]
fn a_write_error_comes_back_for_the_black_fill() {
    for failing_write in [1, 2] {
        let mut transport = RecordingTransport::new().failing_at_write(failing_write);
        let mut last_sent = LastSentFrame::new();

        let result = turn_dark(
            &RevisionADriver,
            &mut transport,
            DarkScreenMethod::BlackFill,
            &mut last_sent,
            &mut Vec::new(),
        );

        assert!(
            matches!(result, Err(ScreenDriverError::Transport(_))),
            "write {failing_write}: {result:?}"
        );
    }
}
