// Checks what the revision A driver writes, write by write.

use std::error::Error;

use tinypane_core::constants::screen::{
    COMMAND_PACKET_BYTES, DISPLAY_BITMAP_CODE, HELLO_CODE, HELLO_REPLY, HELLO_REPLY_TIMEOUT,
    PIXEL_CHUNK_BYTES, SCREEN_HEIGHT, SCREEN_OFF_CODE, SCREEN_ON_CODE, SCREEN_PRODUCT_ID,
    SCREEN_VENDOR_ID, SCREEN_WIDTH, SET_BRIGHTNESS_CODE,
};
use tinypane_core::features::screen::command_packet::parse_command;
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::types::frame::DirtyRect;
use tinypane_core::types::screen::{Brightness, Command, HelloReply};

use crate::tools::log_capture::capture_logs;
use crate::tools::recording_transport::RecordingTransport;

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

fn pixels_of(dirty_rect: DirtyRect) -> Vec<u8> {
    let count = usize::from(dirty_rect.width) * usize::from(dirty_rect.height) * 2;
    (0..count).map(|index| (index % 251) as u8).collect()
}

fn brightness(percent: u8) -> Brightness {
    Brightness::from_percent(percent).unwrap()
}

fn assert_disconnected_on_com7(result: Result<impl std::fmt::Debug, ScreenDriverError>) {
    let error = result.unwrap_err();
    assert!(error.to_string().contains("COM7"), "{error}");
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<std::io::Error>())
            .is_some(),
        "the io error is not reachable through source(): {error:?}"
    );
    match error {
        ScreenDriverError::Transport(ScreenTransportError::Disconnected { port_name, .. }) => {
            assert_eq!(port_name, "COM7");
        }
        other => panic!("expected Transport(Disconnected), got {other:?}"),
    }
}

#[test]
fn a_draw_sends_the_command_alone_and_then_the_pixels() {
    let dirty_rect = rect(10, 10, 32, 32);
    let pixels = pixels_of(dirty_rect);
    let mut transport = RecordingTransport::new();

    RevisionADriver
        .draw_dirty_rect(&mut transport, dirty_rect, &pixels)
        .unwrap();

    assert_eq!(transport.writes[0], [0x02, 0x80, 0xA0, 0xA4, 0x29, 0xC5]);
    assert_eq!(transport.writes[0].len(), COMMAND_PACKET_BYTES);
    assert_eq!(transport.writes[1..].concat(), pixels);
    assert_eq!(pixels.len(), 2048);
}

#[test]
fn a_full_screen_draw_is_one_command_and_seventy_five_pixel_chunks_in_order() {
    let dirty_rect = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
    let pixels = pixels_of(dirty_rect);
    assert_eq!(pixels.len(), 307_200);
    let mut transport = RecordingTransport::new();

    RevisionADriver
        .draw_dirty_rect(&mut transport, dirty_rect, &pixels)
        .unwrap();

    assert_eq!(transport.writes.len(), 1 + 75);
    assert_eq!(transport.writes[0], [0x00, 0x00, 0x04, 0xFD, 0xDF, 0xC5]);
    for chunk in &transport.writes[1..] {
        assert!(chunk.len() <= PIXEL_CHUNK_BYTES);
        assert_eq!(chunk.len() % 2, 0);
    }
    assert_eq!(transport.writes[1..].concat(), pixels);
}

#[test]
fn a_one_pixel_draw_is_a_command_and_one_pixel_write() {
    let mut transport = RecordingTransport::new();
    RevisionADriver
        .draw_dirty_rect(&mut transport, rect(319, 479, 1, 1), &[0xAB, 0xCD])
        .unwrap();
    assert_eq!(transport.writes.len(), 2);
    assert_eq!(transport.writes[0], [0x4F, 0xDD, 0xF4, 0xFD, 0xDF, 0xC5]);
    assert_eq!(transport.writes[1], [0xAB, 0xCD]);
}

#[test]
fn every_other_method_is_exactly_one_command_write() {
    let mut transport = RecordingTransport::new();
    RevisionADriver.send_hello(&mut transport).unwrap();
    assert_eq!(transport.writes.len(), 1);
    assert_eq!(transport.writes[0].len(), COMMAND_PACKET_BYTES);

    for call in 0..3 {
        let mut transport = RecordingTransport::new();
        match call {
            0 => RevisionADriver.set_brightness(&mut transport, brightness(50)),
            1 => RevisionADriver.turn_screen_on(&mut transport),
            _ => RevisionADriver.turn_screen_off(&mut transport),
        }
        .unwrap();
        assert_eq!(transport.writes.len(), 1, "call {call}");
        assert_eq!(
            transport.writes[0].len(),
            COMMAND_PACKET_BYTES,
            "call {call}"
        );
    }
}

#[test]
fn set_brightness_puts_the_level_in_x_with_command_110() {
    for (percent, levels) in [(0u8, [255u16, 255]), (100, [0, 0]), (50, [127, 128])] {
        let mut transport = RecordingTransport::new();
        RevisionADriver
            .set_brightness(&mut transport, brightness(percent))
            .unwrap();
        let bytes = &transport.writes[0];
        assert_eq!(bytes[5], SET_BRIGHTNESS_CODE);
        let packet = parse_command(bytes).unwrap();
        assert_eq!(packet.command, Command::SetBrightness);
        assert!(levels.contains(&packet.x), "{percent}: level {}", packet.x);
        assert_eq!((packet.y, packet.end_x, packet.end_y), (0, 0, 0));
    }
}

#[test]
fn turn_screen_off_is_command_108_and_turn_screen_on_is_109_with_zero_fields() {
    let mut off = RecordingTransport::new();
    RevisionADriver.turn_screen_off(&mut off).unwrap();
    assert_eq!(off.writes[0][5], SCREEN_OFF_CODE);
    assert_eq!(off.writes[0][..5], [0; 5]);

    let mut on = RecordingTransport::new();
    RevisionADriver.turn_screen_on(&mut on).unwrap();
    assert_eq!(on.writes[0][5], SCREEN_ON_CODE);
    assert_eq!(on.writes[0][..5], [0; 5]);
}

#[test]
fn hello_is_six_hello_codes() {
    let mut transport = RecordingTransport::new();
    RevisionADriver.send_hello(&mut transport).unwrap();
    assert_eq!(transport.writes[0], [HELLO_CODE; 6]);
}

#[test]
fn hello_without_a_reply_is_missing_and_logged_once_with_the_port() {
    let mut transport = RecordingTransport::new();
    let (result, lines) = capture_logs(|| RevisionADriver.send_hello(&mut transport));

    assert_eq!(result.unwrap(), HelloReply::Missing);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("COM7"), "{}", lines[0]);
}

#[test]
fn the_connection_continues_after_a_hello_without_a_reply() {
    let mut transport = RecordingTransport::new();
    let (hello, _) = capture_logs(|| RevisionADriver.send_hello(&mut transport));
    hello.unwrap();

    RevisionADriver.turn_screen_on(&mut transport).unwrap();

    assert_eq!(transport.writes.len(), 2);
    assert_eq!(transport.writes[1][5], SCREEN_ON_CODE);
}

#[test]
fn hello_answered_with_six_ones_is_answered_and_logs_nothing() {
    let mut transport = RecordingTransport::new().answering(&HELLO_REPLY);
    let (result, lines) = capture_logs(|| RevisionADriver.send_hello(&mut transport));

    assert_eq!(result.unwrap(), HelloReply::Answered(HELLO_REPLY));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn hello_answered_with_other_bytes_is_answered_with_those_bytes_and_one_warning() {
    let other = [9, 8, 7, 6, 5, 4];
    let mut transport = RecordingTransport::new().answering(&other);
    let (result, lines) = capture_logs(|| RevisionADriver.send_hello(&mut transport));

    assert_eq!(result.unwrap(), HelloReply::Answered(other));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("WARN"), "{}", lines[0]);
}

#[test]
fn the_hello_read_waits_for_the_hello_reply_timeout() {
    let mut transport = RecordingTransport::new();
    let (result, _) = capture_logs(|| RevisionADriver.send_hello(&mut transport));
    result.unwrap();
    assert_eq!(transport.read_timeouts, [HELLO_REPLY_TIMEOUT]);
}

#[test]
fn a_disconnect_during_the_hello_read_is_an_error_and_not_logged() {
    let mut transport = RecordingTransport::new().failing_at_read();
    let (result, lines) = capture_logs(|| RevisionADriver.send_hello(&mut transport));

    assert!(matches!(
        result,
        Err(ScreenDriverError::Transport(
            ScreenTransportError::Disconnected { .. }
        ))
    ));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn a_failing_first_write_is_a_typed_error_naming_the_port_for_every_method() {
    let dirty_rect = rect(0, 0, 4, 4);
    let pixels = pixels_of(dirty_rect);

    let mut transport = RecordingTransport::new().failing_at_write(1);
    assert_disconnected_on_com7(RevisionADriver.send_hello(&mut transport));

    let mut transport = RecordingTransport::new().failing_at_write(1);
    assert_disconnected_on_com7(RevisionADriver.set_brightness(&mut transport, brightness(10)));

    let mut transport = RecordingTransport::new().failing_at_write(1);
    assert_disconnected_on_com7(RevisionADriver.turn_screen_on(&mut transport));

    let mut transport = RecordingTransport::new().failing_at_write(1);
    assert_disconnected_on_com7(RevisionADriver.turn_screen_off(&mut transport));

    let mut transport = RecordingTransport::new().failing_at_write(1);
    assert_disconnected_on_com7(RevisionADriver.draw_dirty_rect(
        &mut transport,
        dirty_rect,
        &pixels,
    ));
    assert_eq!(transport.writes.len(), 1);
}

#[test]
fn a_write_error_among_the_pixels_stops_the_draw_at_once() {
    let dirty_rect = rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT);
    let pixels = pixels_of(dirty_rect);
    let mut transport = RecordingTransport::new().failing_at_write(3);

    let result = RevisionADriver.draw_dirty_rect(&mut transport, dirty_rect, &pixels);

    assert_disconnected_on_com7(result);
    assert_eq!(transport.writes.len(), 3);
}

#[test]
fn an_area_outside_the_screen_or_empty_is_refused_before_any_write() {
    for dirty_rect in [
        rect(0, 0, 0, 10),
        rect(0, 0, 10, 0),
        rect(1, 0, SCREEN_WIDTH, 1),
        rect(0, 1, 1, SCREEN_HEIGHT),
        rect(SCREEN_WIDTH, 0, 1, 1),
        rect(u16::MAX, u16::MAX, u16::MAX, u16::MAX),
    ] {
        let mut transport = RecordingTransport::new();
        let result = RevisionADriver.draw_dirty_rect(&mut transport, dirty_rect, &[0; 8]);
        assert!(
            matches!(result, Err(ScreenDriverError::AreaOutsideScreen { dirty_rect: reported }) if reported == dirty_rect),
            "{dirty_rect:?}: {result:?}"
        );
        assert!(transport.writes.is_empty(), "{dirty_rect:?}");
    }
}

#[test]
fn pixels_of_the_wrong_length_are_refused_before_any_write() {
    let dirty_rect = rect(10, 10, 32, 32);
    let exact = pixels_of(dirty_rect);
    let short = &exact[..exact.len() - 1];
    let mut long = exact.clone();
    long.push(0);

    for (pixels, actual) in [(short, 2047usize), (&long[..], 2049), (&[][..], 0)] {
        let mut transport = RecordingTransport::new();
        let result = RevisionADriver.draw_dirty_rect(&mut transport, dirty_rect, pixels);
        assert!(
            matches!(
                result,
                Err(ScreenDriverError::WrongPixelByteCount { expected: 2048, actual: reported }) if reported == actual
            ),
            "{actual}: {result:?}"
        );
        assert!(transport.writes.is_empty(), "{actual}");
    }
}

#[test]
fn an_area_error_wins_over_a_pixel_count_error() {
    let mut transport = RecordingTransport::new();
    let result = RevisionADriver.draw_dirty_rect(&mut transport, rect(0, 0, 0, 0), &[1, 2, 3]);
    assert!(matches!(
        result,
        Err(ScreenDriverError::AreaOutsideScreen { .. })
    ));
    assert!(transport.writes.is_empty());
}

#[test]
fn the_driver_works_through_a_trait_object() {
    let driver: &dyn ScreenDriver = &RevisionADriver;
    let mut transport = RecordingTransport::new();
    driver.turn_screen_on(&mut transport).unwrap();
    driver
        .draw_dirty_rect(&mut transport, rect(0, 0, 1, 1), &[1, 2])
        .unwrap();
    assert_eq!(transport.writes.len(), 3);
    assert_eq!(transport.writes[0][5], SCREEN_ON_CODE);
    assert_eq!(transport.writes[1][5], DISPLAY_BITMAP_CODE);
}

#[test]
fn the_recording_transport_is_a_screen_transport() {
    fn takes(_transport: &mut dyn ScreenTransport) {}
    takes(&mut RecordingTransport::new());
}

#[test]
fn a_not_found_error_names_the_usb_ids() {
    let error = ScreenTransportError::NotFound {
        vendor_id: SCREEN_VENDOR_ID,
        product_id: SCREEN_PRODUCT_ID,
    };
    assert!(error.to_string().contains("1a86:5722"), "{error}");
}

#[test]
fn a_port_busy_error_names_the_port() {
    let error = ScreenTransportError::PortBusy {
        port_name: "COM7".to_string(),
    };
    assert!(error.to_string().contains("COM7"), "{error}");
}

#[test]
fn a_timed_out_error_names_the_port() {
    let error = ScreenTransportError::TimedOut {
        port_name: "COM7".to_string(),
        timeout: HELLO_REPLY_TIMEOUT,
    };
    assert!(error.to_string().contains("COM7"), "{error}");
}
