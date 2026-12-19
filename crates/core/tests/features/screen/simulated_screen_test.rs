// Checks that the Simulated screen rejects what the real one would.
// Mirrors src/features/screen/.

use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::screen::{
    BYTES_PER_PIXEL, HELLO_REPLY, SCREEN_HEIGHT, SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID, SCREEN_WIDTH,
    SIMULATED_PORT_NAME, SIMULATED_POWER_ON_BYTE,
};
use tinypane_core::features::screen::command_packet::{CommandPacketError, build_command};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_driver::ScreenDriver;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::{
    SimulatedScreen, SimulatedScreenTransport,
};
use tinypane_core::features::screen::simulated_screen_state::ProtocolViolation;
use tinypane_core::types::frame::{DirtyRect, Rgb565};
use tinypane_core::types::screen::{Brightness, Command};

use crate::tools::log_capture::capture_logs;

const SCREEN_PIXEL_BYTES: usize = SCREEN_WIDTH as usize * SCREEN_HEIGHT as usize * BYTES_PER_PIXEL;
const NEVER_WAIT: Duration = Duration::from_secs(5);

// Every test runs inside capture_logs: whatever the Simulated screen logs must never be cached as
// off for another test that captures the same event.
fn quiet(body: impl FnOnce()) {
    capture_logs(body);
}

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

fn pixel_byte_count(dirty_rect: DirtyRect) -> usize {
    usize::from(dirty_rect.width) * usize::from(dirty_rect.height) * BYTES_PER_PIXEL
}

fn gradient_pixels(dirty_rect: DirtyRect) -> Vec<u8> {
    (0..pixel_byte_count(dirty_rect))
        .map(|index| (index % 251) as u8)
        .collect()
}

fn blue_pixels(dirty_rect: DirtyRect) -> Vec<u8> {
    let blue = Rgb565::from_rgb(0, 0, 255).to_bytes();
    blue.iter()
        .copied()
        .cycle()
        .take(pixel_byte_count(dirty_rect))
        .collect()
}

// The picture a Screen shows after power-on and one area drawn with `pixels`.
fn expected_picture(dirty_rect: DirtyRect, pixels: &[u8]) -> Vec<u8> {
    let mut picture = vec![SIMULATED_POWER_ON_BYTE; SCREEN_PIXEL_BYTES];
    let row_bytes = usize::from(dirty_rect.width) * BYTES_PER_PIXEL;
    for row in 0..usize::from(dirty_rect.height) {
        let start = (usize::from(dirty_rect.y) + row) * usize::from(SCREEN_WIDTH) * BYTES_PER_PIXEL
            + usize::from(dirty_rect.x) * BYTES_PER_PIXEL;
        picture[start..start + row_bytes]
            .copy_from_slice(&pixels[row * row_bytes..(row + 1) * row_bytes]);
    }
    picture
}

fn power_on_picture() -> Vec<u8> {
    vec![SIMULATED_POWER_ON_BYTE; SCREEN_PIXEL_BYTES]
}

fn picture_of(screen: &SimulatedScreen) -> Vec<u8> {
    screen.picture().bytes().to_vec()
}

fn brightness(percent: u8) -> Brightness {
    Brightness::from_percent(percent).unwrap()
}

fn hello() -> [u8; 6] {
    build_command(Command::Hello, rect(0, 0, 0, 0))
}

fn screen_on() -> [u8; 6] {
    build_command(Command::ScreenOn, rect(0, 0, 0, 0))
}

fn screen_off() -> [u8; 6] {
    build_command(Command::ScreenOff, rect(0, 0, 0, 0))
}

fn set_brightness_level(level: u16) -> [u8; 6] {
    build_command(Command::SetBrightness, rect(level, 0, 0, 0))
}

fn display_bitmap(dirty_rect: DirtyRect) -> [u8; 6] {
    build_command(Command::DisplayBitmap, dirty_rect)
}

fn connect(screen: &SimulatedScreen) -> SimulatedScreenTransport {
    screen.connect().ok().unwrap()
}

fn connect_error(screen: &SimulatedScreen) -> ScreenTransportError {
    screen.connect().err().unwrap()
}

fn send(transport: &mut SimulatedScreenTransport, bytes: &[u8]) {
    transport.write_packet(bytes).unwrap();
}

fn send_in_chunks(transport: &mut SimulatedScreenTransport, bytes: &[u8], chunk_size: usize) {
    for chunk in bytes.chunks(chunk_size) {
        send(transport, chunk);
    }
}

fn draw(transport: &mut SimulatedScreenTransport, dirty_rect: DirtyRect, pixels: &[u8]) {
    send(transport, &display_bitmap(dirty_rect));
    send_in_chunks(transport, pixels, 4096);
}

fn read(
    transport: &mut SimulatedScreenTransport,
    length: usize,
    timeout: Duration,
) -> Result<Vec<u8>, ScreenTransportError> {
    let mut buffer = vec![0; length];
    transport.read_reply(&mut buffer, timeout)?;
    Ok(buffer)
}

fn assert_disconnected(result: Result<(), ScreenTransportError>, expected_port_name: &str) {
    match result.err() {
        Some(ScreenTransportError::Disconnected { port_name, source }) => {
            assert_eq!(port_name, expected_port_name);
            assert_eq!(source.kind(), io::ErrorKind::NotConnected);
        }
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

fn assert_read_disconnected(
    result: Result<Vec<u8>, ScreenTransportError>,
    expected_port_name: &str,
) {
    assert_disconnected(result.map(|_| ()), expected_port_name);
}

fn assert_not_found(error: ScreenTransportError) {
    match error {
        ScreenTransportError::NotFound {
            vendor_id,
            product_id,
        } => {
            assert_eq!(vendor_id, SCREEN_VENDOR_ID);
            assert_eq!(product_id, SCREEN_PRODUCT_ID);
        }
        other => panic!("expected NotFound, got {other:?}"),
    }
}

fn assert_port_busy(error: ScreenTransportError, expected_port_name: &str) {
    match error {
        ScreenTransportError::PortBusy { port_name } => assert_eq!(port_name, expected_port_name),
        other => panic!("expected PortBusy, got {other:?}"),
    }
}

fn assert_timed_out(result: Result<Vec<u8>, ScreenTransportError>, expected_port_name: &str) {
    match result.err() {
        Some(ScreenTransportError::TimedOut { port_name, .. }) => {
            assert_eq!(port_name, expected_port_name);
        }
        other => panic!("expected TimedOut, got {other:?}"),
    }
}

fn assert_no_violation(screen: &SimulatedScreen) {
    assert_eq!(screen.protocol_violations(), 0);
    assert_eq!(screen.last_protocol_violation(), None);
}

// A screen that has had one violation: a command with a stray byte.
fn desynced_screen() -> (SimulatedScreen, SimulatedScreenTransport) {
    let screen = SimulatedScreen::new();
    let mut transport = connect(&screen);
    let mut glued = screen_on().to_vec();
    glued.push(0);
    send(&mut transport, &glued);
    assert_eq!(screen.protocol_violations(), 1);
    (screen, transport)
}

fn assert_send_and_sync<T: Send + Sync>() {}

// Power-on

#[test]
fn a_new_screen_starts_white_dark_and_clean_under_the_simulated_port_name() {
    quiet(|| {
        assert_send_and_sync::<SimulatedScreen>();
        let screen = SimulatedScreen::new();

        assert!(picture_of(&screen) == power_on_picture());
        assert!(!screen.is_backlight_on());
        assert!(screen.brightness().is_none());
        assert!(!screen.is_port_open());
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert_no_violation(&screen);

        let mut transport = connect(&screen);
        screen.unplug();
        assert_disconnected(transport.write_packet(&hello()), SIMULATED_PORT_NAME);
    });
}

#[test]
fn the_default_screen_is_a_new_screen() {
    quiet(|| {
        let screen = SimulatedScreen::default();

        assert!(picture_of(&screen) == power_on_picture());
        assert!(!screen.is_backlight_on());
        assert!(screen.connect().is_ok());
    });
}

// Commands while idle

#[test]
fn each_single_command_packet_is_accepted_alone() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);

        send(&mut transport, &hello());
        send(&mut transport, &screen_on());
        send(&mut transport, &screen_off());
        send(&mut transport, &set_brightness_level(100));
        draw(&mut transport, area, &gradient_pixels(area));

        assert_no_violation(&screen);
    });
}

#[test]
fn a_command_glued_to_a_stray_byte_is_a_violation_without_effect() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let mut glued = screen_on().to_vec();
        glued.push(0);

        send(&mut transport, &glued);

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(
            screen.last_protocol_violation(),
            Some(ProtocolViolation::InvalidCommand(
                CommandPacketError::WrongLength { actual: 7 }
            ))
        );
        assert!(!screen.is_backlight_on());
    });
}

#[test]
fn a_bitmap_command_glued_to_its_first_pixels_is_a_violation_without_effect() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let mut glued = display_bitmap(area).to_vec();
        glued.extend_from_slice(&[0, 0, 0, 0]);

        send(&mut transport, &glued);

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(
            screen.last_protocol_violation(),
            Some(ProtocolViolation::InvalidCommand(
                CommandPacketError::WrongLength { actual: 10 }
            ))
        );
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(picture_of(&screen) == power_on_picture());
    });
}

#[test]
fn two_commands_in_one_write_are_a_violation_without_effect() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let mut glued = screen_on().to_vec();
        glued.extend_from_slice(&set_brightness_level(10));

        send(&mut transport, &glued);

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(
            screen.last_protocol_violation(),
            Some(ProtocolViolation::InvalidCommand(
                CommandPacketError::WrongLength { actual: 12 }
            ))
        );
        assert!(!screen.is_backlight_on());
        assert!(screen.brightness().is_none());
    });
}

#[test]
fn a_write_that_is_no_command_names_what_is_wrong_with_it() {
    quiet(|| {
        let mut unknown_code = [0; 6];
        unknown_code[5] = 101;
        let mut malformed_hello = hello();
        malformed_hello[0] = 1;
        let cases: Vec<(Vec<u8>, CommandPacketError)> = vec![
            (vec![], CommandPacketError::WrongLength { actual: 0 }),
            (vec![0; 5], CommandPacketError::WrongLength { actual: 5 }),
            (
                unknown_code.to_vec(),
                CommandPacketError::UnknownCommand { code: 101 },
            ),
            (malformed_hello.to_vec(), CommandPacketError::MalformedHello),
            (
                set_brightness_level(256).to_vec(),
                CommandPacketError::BrightnessLevelOutOfRange { level: 256 },
            ),
        ];

        for (bytes, expected_error) in cases {
            let screen = SimulatedScreen::new();
            let mut transport = connect(&screen);

            send(&mut transport, &bytes);

            assert_eq!(screen.protocol_violations(), 1, "{bytes:?}");
            assert_eq!(
                screen.last_protocol_violation(),
                Some(ProtocolViolation::InvalidCommand(expected_error)),
                "{bytes:?}"
            );
        }
    });
}

#[test]
fn the_lowest_valid_brightness_level_is_not_a_violation() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        send(&mut transport, &set_brightness_level(255));

        assert_no_violation(&screen);
        assert!(screen.brightness() == Some(brightness(0)));
    });
}

// Pixels

#[test]
fn a_bitmap_takes_exactly_its_pixel_bytes_and_then_a_command_again() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let pixels = blue_pixels(area);

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels);
        assert_eq!(pixels.len(), 2048);
        send(&mut transport, &screen_on());

        assert_no_violation(&screen);
        assert!(screen.is_backlight_on());
        assert_eq!(screen.pixel_bytes_received(), 2048);
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn the_same_picture_results_from_any_split_of_the_pixel_bytes() {
    quiet(|| {
        let area = rect(10, 10, 32, 32);
        let pixels = gradient_pixels(area);
        let expected = expected_picture(area, &pixels);

        for chunk_size in [4096, 64, 7, 1] {
            let screen = SimulatedScreen::new();
            let mut transport = connect(&screen);

            send(&mut transport, &display_bitmap(area));
            send_in_chunks(&mut transport, &pixels, chunk_size);
            send(&mut transport, &screen_on());

            assert_no_violation(&screen);
            assert!(screen.is_backlight_on(), "chunk size {chunk_size}");
            assert!(picture_of(&screen) == expected, "chunk size {chunk_size}");
        }
    });
}

#[test]
fn a_write_may_end_in_the_middle_of_a_row_and_the_next_continues_there() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(300, 470, 20, 10);
        let pixels = gradient_pixels(area);
        let first_part = 20 * BYTES_PER_PIXEL + 6;

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels[..first_part]);
        send(&mut transport, &pixels[first_part..]);

        assert_no_violation(&screen);
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn an_empty_write_while_pixels_are_missing_changes_nothing() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, 4, 4);
        let pixels = gradient_pixels(area);

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels[..10]);
        send(&mut transport, &[]);
        assert_eq!(screen.pixel_bytes_received(), 10);
        send(&mut transport, &pixels[10..]);
        send(&mut transport, &screen_on());

        assert_no_violation(&screen);
        assert!(screen.is_backlight_on());
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn the_last_pixel_of_the_screen_can_be_drawn_alone() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(SCREEN_WIDTH - 1, SCREEN_HEIGHT - 1, 1, 1);
        let pixels = [0x12, 0x34];

        draw(&mut transport, area, &pixels);

        assert_no_violation(&screen);
        assert_eq!(screen.pixel_bytes_received(), 2);
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn the_whole_screen_can_be_drawn_at_once() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
        let pixels = gradient_pixels(area);
        assert_eq!(pixels.len(), SCREEN_PIXEL_BYTES);

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels);
        send(&mut transport, &screen_on());

        assert_no_violation(&screen);
        assert!(screen.is_backlight_on());
        assert_eq!(screen.pixel_bytes_received(), SCREEN_PIXEL_BYTES);
        assert!(picture_of(&screen) == pixels);
    });
}

#[test]
fn a_write_running_one_byte_past_the_area_is_a_violation_and_none_of_it_is_drawn() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let pixels = gradient_pixels(area);

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels[..2047]);
        send(&mut transport, &[0x00, 0x00]);

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(
            screen.last_protocol_violation(),
            Some(ProtocolViolation::PixelOverrun {
                remaining: 1,
                actual: 2
            })
        );
        assert_eq!(screen.pixel_bytes_received(), 2047);
        let mut expected = expected_picture(area, &pixels);
        let last_byte = ((41 * usize::from(SCREEN_WIDTH)) + 41) * BYTES_PER_PIXEL + 1;
        expected[last_byte] = SIMULATED_POWER_ON_BYTE;
        assert!(picture_of(&screen) == expected);
    });
}

#[test]
fn one_write_longer_than_the_whole_area_draws_and_counts_nothing() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &vec![0; 2049]);

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(
            screen.last_protocol_violation(),
            Some(ProtocolViolation::PixelOverrun {
                remaining: 2048,
                actual: 2049
            })
        );
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(picture_of(&screen) == power_on_picture());
    });
}

#[test]
fn an_area_outside_the_screen_is_a_violation() {
    quiet(|| {
        let areas = [
            rect(300, 10, 21, 10),
            rect(10, 479, 10, 2),
            rect(300, 479, 21, 2),
            rect(10, 10, 0, 5),
            rect(10, 10, 5, 0),
        ];

        for area in areas {
            let screen = SimulatedScreen::new();
            let mut transport = connect(&screen);

            send(&mut transport, &display_bitmap(area));

            assert_eq!(screen.protocol_violations(), 1, "{area:?}");
            assert!(
                matches!(
                    screen.last_protocol_violation(),
                    Some(ProtocolViolation::InvalidCommand(
                        CommandPacketError::AreaOutsideScreen { .. }
                    ))
                ),
                "{area:?}"
            );
        }
    });
}

#[test]
fn a_command_sent_while_pixels_are_missing_is_taken_as_pixels() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, 32, 32);
        let command = screen_on();

        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &command);

        assert_no_violation(&screen);
        assert!(!screen.is_backlight_on());
        assert_eq!(screen.pixel_bytes_received(), 6);
        assert!(screen.picture().bytes()[..6] == command);
    });
}

// After a violation

#[test]
fn a_screen_that_had_a_violation_ignores_every_write() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, 8, 8);
        draw(&mut transport, area, &gradient_pixels(area));
        send(&mut transport, &screen_on());
        send(&mut transport, &set_brightness_level(100));
        let picture_before = picture_of(&screen);
        let brightness_before = screen.brightness();
        assert!(brightness_before.is_some());
        let received_before = screen.pixel_bytes_received();
        send(&mut transport, &[1, 2, 3]);
        let last_violation = screen.last_protocol_violation();
        assert_eq!(screen.protocol_violations(), 1);

        send(&mut transport, &screen_off());
        send(&mut transport, &set_brightness_level(200));
        let full = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
        draw(&mut transport, full, &blue_pixels(full));
        send(&mut transport, &[9, 9, 9]);
        send(&mut transport, &hello());

        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(screen.last_protocol_violation(), last_violation);
        assert_eq!(screen.pixel_bytes_received(), received_before);
        assert!(screen.is_backlight_on());
        assert!(screen.brightness() == brightness_before);
        assert!(picture_of(&screen) == picture_before);
        assert_timed_out(read(&mut transport, 6, NEVER_WAIT), SIMULATED_PORT_NAME);
    });
}

#[test]
fn closing_and_reopening_the_port_does_not_bring_a_desynced_screen_back() {
    quiet(|| {
        let (screen, transport) = desynced_screen();

        drop(transport);
        let mut reopened = connect(&screen);
        send(&mut reopened, &screen_on());

        assert!(!screen.is_backlight_on());
        assert_eq!(screen.protocol_violations(), 1);
    });
}

#[test]
fn unplug_and_replug_bring_a_desynced_screen_back_and_keep_the_violation_count() {
    quiet(|| {
        let (screen, transport) = desynced_screen();
        let last_violation = screen.last_protocol_violation();
        drop(transport);

        screen.unplug();
        screen.replug(SIMULATED_PORT_NAME);
        let mut reconnected = connect(&screen);
        send(&mut reconnected, &screen_on());

        assert!(screen.is_backlight_on());
        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(screen.last_protocol_violation(), last_violation);
    });
}

#[test]
fn reset_counters_clears_the_reports_but_not_the_desync() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, 8, 8);
        draw(&mut transport, area, &gradient_pixels(area));
        send(&mut transport, &[1, 2, 3]);
        assert_eq!(screen.protocol_violations(), 1);
        assert!(screen.pixel_bytes_received() > 0);

        screen.reset_counters();

        assert_eq!(screen.protocol_violations(), 0);
        assert_eq!(screen.last_protocol_violation(), None);
        assert_eq!(screen.pixel_bytes_received(), 0);
        send(&mut transport, &screen_on());
        assert!(!screen.is_backlight_on());
        assert_eq!(screen.protocol_violations(), 0);
    });
}

// Port, plug, sleep, speed

#[test]
fn after_an_unplug_the_old_port_is_disconnected_and_nothing_is_found() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        screen.unplug();
        screen.unplug();

        assert_disconnected(transport.write_packet(&screen_on()), SIMULATED_PORT_NAME);
        assert_read_disconnected(read(&mut transport, 6, NEVER_WAIT), SIMULATED_PORT_NAME);
        assert_not_found(connect_error(&screen));
        assert!(!screen.is_backlight_on());
    });
}

#[test]
fn a_replug_under_another_name_is_a_screen_powered_on_afresh() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut old_transport = connect(&screen);
        let area = rect(0, 0, 8, 8);
        draw(&mut old_transport, area, &gradient_pixels(area));
        send(&mut old_transport, &screen_on());
        send(&mut old_transport, &set_brightness_level(100));

        screen.replug("SIM2");

        assert!(picture_of(&screen) == power_on_picture());
        assert!(!screen.is_backlight_on());
        assert!(screen.brightness().is_none());
        let mut new_transport = connect(&screen);
        send(&mut new_transport, &screen_on());
        assert!(screen.is_backlight_on());
        screen.unplug();
        assert_disconnected(new_transport.write_packet(&screen_on()), "SIM2");
        assert_read_disconnected(read(&mut new_transport, 6, NEVER_WAIT), "SIM2");
    });
}

#[test]
fn a_replug_leaves_the_old_transport_dead_and_its_drop_does_not_close_the_new_port() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut old_transport = connect(&screen);

        screen.replug("SIM2");
        let mut new_transport = connect(&screen);

        assert_disconnected(
            old_transport.write_packet(&screen_on()),
            SIMULATED_PORT_NAME,
        );
        assert!(screen.is_port_open());
        drop(old_transport);
        assert!(screen.is_port_open());
        send(&mut new_transport, &screen_on());
        assert!(screen.is_backlight_on());
    });
}

#[test]
fn a_replug_while_still_plugged_in_is_a_power_cycle() {
    quiet(|| {
        let (screen, _transport) = desynced_screen();

        screen.replug(SIMULATED_PORT_NAME);
        let mut reconnected = connect(&screen);
        send(&mut reconnected, &screen_on());

        assert!(screen.is_backlight_on());
    });
}

#[test]
fn after_an_unplug_in_the_middle_of_a_picture_the_next_command_is_accepted_at_once() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &gradient_pixels(area)[..1000]);

        screen.unplug();
        screen.replug(SIMULATED_PORT_NAME);
        let mut reconnected = connect(&screen);
        send(&mut reconnected, &screen_on());

        assert_no_violation(&screen);
        assert!(screen.is_backlight_on());
    });
}

#[test]
fn a_port_closed_in_the_middle_of_a_picture_still_waits_for_the_missing_pixels() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let pixels = gradient_pixels(area);
        send(&mut transport, &display_bitmap(area));
        send(&mut transport, &pixels[..1000]);

        drop(transport);
        let mut reconnected = connect(&screen);
        send(&mut reconnected, &pixels[1000..]);
        send(&mut reconnected, &screen_on());

        assert_no_violation(&screen);
        assert!(screen.is_backlight_on());
        assert_eq!(screen.pixel_bytes_received(), 2048);
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn a_busy_port_refuses_a_connection_until_it_is_freed() {
    quiet(|| {
        let screen = SimulatedScreen::new();

        screen.set_port_busy(true);
        assert_port_busy(connect_error(&screen), SIMULATED_PORT_NAME);
        screen.set_port_busy(false);

        assert!(screen.connect().is_ok());
    });
}

#[test]
fn a_port_that_becomes_busy_while_connected_keeps_working_until_it_is_dropped() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        screen.set_port_busy(true);
        send(&mut transport, &screen_on());
        assert!(screen.is_backlight_on());
        assert!(screen.is_port_open());
        drop(transport);

        assert_port_busy(connect_error(&screen), SIMULATED_PORT_NAME);
    });
}

#[test]
fn a_busy_port_stays_busy_across_a_power_cycle() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        screen.set_port_busy(true);

        screen.unplug();
        screen.replug(SIMULATED_PORT_NAME);

        assert_port_busy(connect_error(&screen), SIMULATED_PORT_NAME);
    });
}

#[test]
fn a_second_connection_is_refused_while_one_is_open() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let first = connect(&screen);

        assert_port_busy(connect_error(&screen), SIMULATED_PORT_NAME);
        drop(first);

        assert!(screen.connect().is_ok());
    });
}

#[test]
fn a_sleeping_pc_cannot_reach_the_screen_and_the_same_transport_works_after_resume() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, 8, 8);
        draw(&mut transport, area, &gradient_pixels(area));
        send(&mut transport, &screen_on());
        send(&mut transport, &set_brightness_level(100));
        let picture_before = picture_of(&screen);
        let brightness_before = screen.brightness();

        screen.sleep();
        assert_disconnected(transport.write_packet(&screen_off()), SIMULATED_PORT_NAME);
        assert_read_disconnected(read(&mut transport, 6, NEVER_WAIT), SIMULATED_PORT_NAME);
        assert_not_found(connect_error(&screen));
        screen.resume();

        assert!(screen.is_backlight_on());
        assert!(screen.brightness() == brightness_before);
        assert!(picture_of(&screen) == picture_before);
        send(&mut transport, &screen_off());
        assert!(!screen.is_backlight_on());
        assert_no_violation(&screen);
    });
}

#[test]
fn an_unplug_during_sleep_is_still_dead_after_resume_until_a_replug() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        screen.sleep();
        screen.unplug();
        screen.resume();

        assert_disconnected(transport.write_packet(&screen_on()), SIMULATED_PORT_NAME);
        assert_not_found(connect_error(&screen));
        screen.replug(SIMULATED_PORT_NAME);
        assert!(screen.connect().is_ok());
    });
}

#[test]
fn a_throttled_link_takes_the_time_of_220_kilobytes_per_second() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        screen.set_link_throttled(true);
        let mut transport = connect(&screen);
        let area = rect(0, 0, 110, 100);
        let pixels = gradient_pixels(area);
        assert_eq!(pixels.len(), 22_000);

        let started = Instant::now();
        send(&mut transport, &display_bitmap(area));
        send_in_chunks(&mut transport, &pixels, 64);
        let elapsed = started.elapsed();

        assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");
        assert_no_violation(&screen);
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
    });
}

#[test]
fn a_pause_in_the_traffic_is_not_made_up_for_by_faster_writes_later() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        screen.set_link_throttled(true);
        let mut transport = connect(&screen);
        let area = rect(0, 0, 110, 100);
        let pixels = gradient_pixels(area);
        send(&mut transport, &screen_on());
        thread::sleep(Duration::from_millis(150));

        let started = Instant::now();
        send(&mut transport, &display_bitmap(area));
        send_in_chunks(&mut transport, &pixels, 64);

        assert!(started.elapsed() >= Duration::from_millis(100));
    });
}

#[test]
fn an_unthrottled_link_takes_a_full_screen_in_under_a_second() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
        let pixels = gradient_pixels(area);

        let started = Instant::now();
        draw(&mut transport, area, &pixels);
        let elapsed = started.elapsed();

        assert!(elapsed < Duration::from_millis(1000), "{elapsed:?}");
        assert_eq!(screen.pixel_bytes_received(), SCREEN_PIXEL_BYTES);
    });
}

#[test]
fn inspection_and_unplug_never_wait_for_a_throttled_write_and_that_write_applies_nothing() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        screen.set_link_throttled(true);
        let mut transport = connect(&screen);
        let area = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
        send(&mut transport, &display_bitmap(area));
        let pixels = vec![0x55; SCREEN_PIXEL_BYTES];
        let (started_sender, started_receiver) = mpsc::channel();
        let writer = thread::spawn(move || {
            let mut result = None;
            capture_logs(|| {
                started_sender.send(()).unwrap();
                result = Some(transport.write_packet(&pixels));
            });
            result.unwrap()
        });
        started_receiver.recv().unwrap();
        thread::sleep(Duration::from_millis(50));

        let inspect_started = Instant::now();
        let received_during_write = screen.pixel_bytes_received();
        let inspect_elapsed = inspect_started.elapsed();
        let unplug_started = Instant::now();
        screen.unplug();
        let unplug_elapsed = unplug_started.elapsed();
        let write_result = writer.join().unwrap();

        assert!(
            inspect_elapsed < Duration::from_millis(700),
            "{inspect_elapsed:?}"
        );
        assert!(
            unplug_elapsed < Duration::from_millis(700),
            "{unplug_elapsed:?}"
        );
        assert_eq!(received_during_write, 0);
        assert_disconnected(write_result, SIMULATED_PORT_NAME);
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(picture_of(&screen) == power_on_picture());
    });
}

// Reports

#[test]
fn pixel_bytes_are_counted_without_commands_across_pictures_and_a_replug() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let pixels = gradient_pixels(area);
        draw(&mut transport, area, &pixels);
        send(&mut transport, &screen_on());
        draw(&mut transport, area, &pixels);
        assert_eq!(screen.pixel_bytes_received(), 4096);
        send(&mut transport, &[1, 2, 3]);
        assert_eq!(screen.protocol_violations(), 1);
        let last_violation = screen.last_protocol_violation();
        drop(transport);

        screen.unplug();
        screen.replug(SIMULATED_PORT_NAME);
        let mut reconnected = connect(&screen);
        draw(&mut reconnected, area, &pixels);

        assert_eq!(screen.pixel_bytes_received(), 6144);
        assert_eq!(screen.protocol_violations(), 1);
        assert_eq!(screen.last_protocol_violation(), last_violation);
    });
}

#[test]
fn brightness_set_through_the_driver_is_reported_as_the_same_percent() {
    quiet(|| {
        for percent in [0, 50, 100] {
            let screen = SimulatedScreen::new();
            let mut transport = connect(&screen);

            RevisionADriver
                .set_brightness(&mut transport, brightness(percent))
                .unwrap();

            assert!(
                screen.brightness() == Some(brightness(percent)),
                "{percent}"
            );
            assert_no_violation(&screen);
        }
    });
}

#[test]
fn screen_off_and_on_switch_the_backlight_and_keep_picture_and_brightness() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        let area = rect(10, 10, 32, 32);
        let pixels = gradient_pixels(area);
        draw(&mut transport, area, &pixels);
        RevisionADriver
            .set_brightness(&mut transport, brightness(50))
            .unwrap();

        RevisionADriver.turn_screen_on(&mut transport).unwrap();
        assert!(screen.is_backlight_on());
        RevisionADriver.turn_screen_off(&mut transport).unwrap();
        assert!(!screen.is_backlight_on());
        RevisionADriver.turn_screen_on(&mut transport).unwrap();
        RevisionADriver.turn_screen_off(&mut transport).unwrap();

        assert!(screen.brightness() == Some(brightness(50)));
        assert!(picture_of(&screen) == expected_picture(area, &pixels));
        assert_no_violation(&screen);
    });
}

#[test]
fn the_port_is_open_only_while_a_connection_is_alive() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        assert!(!screen.is_port_open());

        let transport = connect(&screen);
        assert!(screen.is_port_open());
        drop(transport);
        assert!(!screen.is_port_open());

        let _held = connect(&screen);
        screen.unplug();
        assert!(!screen.is_port_open());
    });
}

#[test]
fn hello_is_answered_once_with_the_reply_and_a_second_read_times_out_at_once() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        send(&mut transport, &hello());
        let reply = read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT).ok();
        let started = Instant::now();
        let second = read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT);
        let elapsed = started.elapsed();

        assert!(reply.as_deref() == Some(&HELLO_REPLY[..]));
        match second.err() {
            Some(ScreenTransportError::TimedOut { port_name, timeout }) => {
                assert_eq!(port_name, SIMULATED_PORT_NAME);
                assert_eq!(timeout, NEVER_WAIT);
            }
            other => panic!("expected TimedOut, got {other:?}"),
        }
        assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
        assert_no_violation(&screen);
    });
}

#[test]
fn a_second_hello_replaces_the_waiting_reply_instead_of_queueing_another() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);

        send(&mut transport, &hello());
        send(&mut transport, &hello());

        assert!(read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT).is_ok());
        assert_timed_out(
            read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT),
            SIMULATED_PORT_NAME,
        );
    });
}

#[test]
fn a_read_for_more_bytes_than_wait_times_out_and_drops_them() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        send(&mut transport, &hello());

        let too_long = read(&mut transport, HELLO_REPLY.len() + 1, NEVER_WAIT);
        let afterwards = read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT);

        assert_timed_out(too_long, SIMULATED_PORT_NAME);
        assert_timed_out(afterwards, SIMULATED_PORT_NAME);
    });
}

#[test]
fn a_reply_not_read_before_the_port_closed_is_gone_after_a_reconnect() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        send(&mut transport, &hello());
        drop(transport);

        let mut reconnected = connect(&screen);

        assert_timed_out(
            read(&mut reconnected, HELLO_REPLY.len(), NEVER_WAIT),
            SIMULATED_PORT_NAME,
        );
    });
}

#[test]
fn a_clone_is_the_same_screen() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let clone = screen.clone();
        let mut transport = connect(&clone);

        send(&mut transport, &screen_on());
        assert!(screen.is_backlight_on());
        assert!(screen.is_port_open());
        screen.unplug();

        assert_not_found(connect_error(&clone));
    });
}

// One source for protocol facts

#[test]
fn the_driver_and_the_simulated_screen_read_every_area_the_same_way() {
    quiet(|| {
        let areas = [
            rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT),
            rect(10, 10, 32, 32),
            rect(SCREEN_WIDTH - 1, SCREEN_HEIGHT - 1, 1, 1),
        ];

        for area in areas {
            let screen = SimulatedScreen::new();
            let mut transport = connect(&screen);
            let pixels = gradient_pixels(area);

            RevisionADriver
                .draw_dirty_rect(&mut transport, area, &pixels)
                .unwrap();

            assert_no_violation(&screen);
            assert_eq!(screen.pixel_bytes_received(), pixels.len(), "{area:?}");
            assert!(
                picture_of(&screen) == expected_picture(area, &pixels),
                "{area:?}"
            );
        }
    });
}

// Write hang

/// Only stops a hang: the machine may be saturated.
const HANG_LIMIT: Duration = Duration::from_secs(30);

fn wait_until_write_is_blocked(screen: &SimulatedScreen) {
    let deadline = Instant::now() + HANG_LIMIT;
    while !screen.is_write_blocked() {
        assert!(Instant::now() < deadline, "no write was ever blocked");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A Screen that has been told to draw `area` and whose pixel write is blocked in the hang, and
/// the thread of that write.
fn block_a_pixel_write(
    screen: &SimulatedScreen,
    area: DirtyRect,
) -> thread::JoinHandle<Result<(), ScreenTransportError>> {
    let mut transport = connect(screen);
    send(&mut transport, &display_bitmap(area));
    screen.set_write_hang(true);
    let pixels = gradient_pixels(area);
    let writer = thread::spawn(move || {
        let mut result = None;
        capture_logs(|| result = Some(transport.write_packet(&pixels)));
        result.unwrap()
    });
    wait_until_write_is_blocked(screen);
    writer
}

#[test]
fn a_write_in_the_hang_does_not_return_counts_nothing_and_draws_nothing_while_inspection_answers() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let area = rect(0, 0, 110, 100);

        let writer = block_a_pixel_write(&screen, area);

        assert!(screen.is_write_blocked());
        assert!(!writer.is_finished());
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(screen.is_port_open());
        assert!(picture_of(&screen) == power_on_picture());
        assert_eq!(screen.protocol_violations(), 0);
        screen.set_write_hang(false);
        writer.join().unwrap().unwrap();
    });
}

#[test]
fn ending_the_hang_lets_the_blocked_write_go_on_as_a_normal_one_and_later_writes_are_normal() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let area = rect(0, 0, 110, 100);
        let writer = block_a_pixel_write(&screen, area);

        screen.set_write_hang(false);

        writer.join().unwrap().unwrap();
        assert!(!screen.is_write_blocked());
        assert_eq!(screen.pixel_bytes_received(), pixel_byte_count(area));
        assert!(picture_of(&screen) == expected_picture(area, &gradient_pixels(area)));
        assert_no_violation(&screen);
        let mut transport = connect_again_after_drop(&screen);
        send(&mut transport, &screen_off());
        assert!(!screen.is_backlight_on());
    });
}

/// The writer thread ended and dropped its transport, so the port is free again.
fn connect_again_after_drop(screen: &SimulatedScreen) -> SimulatedScreenTransport {
    assert!(!screen.is_port_open());
    connect(screen)
}

#[test]
fn an_unplug_ends_a_blocked_write_with_disconnected_and_applies_nothing() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let writer = block_a_pixel_write(&screen, rect(0, 0, 110, 100));

        screen.unplug();

        assert_disconnected(writer.join().unwrap(), SIMULATED_PORT_NAME);
        assert!(!screen.is_write_blocked());
        assert_eq!(screen.pixel_bytes_received(), 0);
        assert!(picture_of(&screen) == power_on_picture());
    });
}

#[test]
fn a_write_after_the_hang_ended_is_not_blocked_and_reads_are_not_held_by_the_hang() {
    quiet(|| {
        let screen = SimulatedScreen::new();
        let mut transport = connect(&screen);
        screen.set_write_hang(true);
        screen.set_write_hang(false);
        send(&mut transport, &hello());
        screen.set_write_hang(true);

        let reply = read(&mut transport, HELLO_REPLY.len(), NEVER_WAIT).unwrap();

        assert_eq!(reply, HELLO_REPLY);
        assert!(!screen.is_write_blocked());
        screen.set_write_hang(false);
        send(&mut transport, &screen_off());
        assert!(!screen.is_backlight_on());
    });
}
