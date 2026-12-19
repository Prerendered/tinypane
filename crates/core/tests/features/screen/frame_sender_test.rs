// Covers sending what changed in one Frame, in pieces, and the record of what the Screen shows.

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{MAX_DIRTY_RECT_BYTES, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::features::screen::command_packet::{
    calculate_pixel_byte_count, parse_area, parse_command,
};
use tinypane_core::features::screen::frame_sender::{LastSentFrame, send_frame, split_dirty_rect};
use tinypane_core::features::screen::native_frame::copy_dirty_rect;
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use tinypane_core::features::screen::screen_transport::ScreenTransportError;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::frame::{DirtyRect, Frame, NativeFrame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, Command, FrameSendOutcome};

use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::recording_transport::RecordingTransport;

fn rect(x: u16, y: u16, width: u16, height: u16) -> DirtyRect {
    DirtyRect {
        x,
        y,
        width,
        height,
    }
}

fn full_screen() -> DirtyRect {
    rect(0, 0, SCREEN_WIDTH, SCREEN_HEIGHT)
}

fn solid_native_frame(colour: Rgb565) -> NativeFrame {
    let mut frame = Frame::new(Orientation::Portrait);
    fill_frame_area(&mut frame, 0, 0, SCREEN_WIDTH, SCREEN_HEIGHT, colour);
    build_native_frame(&frame)
}

/// `base` with the areas painted in another colour.
fn changed_in(base: &NativeFrame, areas: &[DirtyRect], colour: Rgb565) -> NativeFrame {
    let painted = solid_native_frame(colour);
    let mut result = base.clone();
    for area in areas {
        copy_dirty_rect(&painted, *area, &mut result);
    }
    result
}

/// What the writes of one `send_frame` say: each command with the bytes that followed it.
fn read_commands(writes: &[Vec<u8>]) -> Vec<(DirtyRect, usize)> {
    let mut commands = Vec::new();
    let mut index = 0;
    while index < writes.len() {
        let packet = parse_command(&writes[index]).unwrap();
        assert_eq!(packet.command, Command::DisplayBitmap);
        let area = parse_area(packet).unwrap();
        index += 1;
        let expected = calculate_pixel_byte_count(area);
        let mut received = 0;
        while received < expected {
            received += writes[index].len();
            index += 1;
        }
        assert_eq!(received, expected, "the pixels of {area:?}");
        commands.push((area, received));
    }
    commands
}

fn send(
    transport: &mut RecordingTransport,
    last_sent: &mut LastSentFrame,
    newest: &NativeFrame,
) -> Result<FrameSendOutcome, ScreenDriverError> {
    let mut pixels = Vec::new();
    send_frame(
        &RevisionADriver,
        transport,
        last_sent,
        newest,
        &mut pixels,
        || false,
    )
}

fn red() -> Rgb565 {
    Rgb565::from_rgb(255, 0, 0)
}

fn blue() -> Rgb565 {
    Rgb565::from_rgb(0, 0, 255)
}

fn green() -> Rgb565 {
    Rgb565::from_rgb(0, 255, 0)
}

// ---------------------------------------------------------------------------------------------
// split_dirty_rect

#[test]
fn the_full_screen_is_split_into_ten_pieces_of_48_rows() {
    let pieces: Vec<DirtyRect> = split_dirty_rect(full_screen()).collect();

    assert_eq!(pieces.len(), 10);
    for (index, piece) in pieces.iter().enumerate() {
        assert_eq!(*piece, rect(0, index as u16 * 48, 320, 48));
        assert!(calculate_pixel_byte_count(*piece) <= MAX_DIRTY_RECT_BYTES);
    }
}

#[test]
fn pieces_run_top_to_bottom_without_a_gap_or_an_overlap() {
    let area = rect(16, 8, 200, 464);
    let pieces: Vec<DirtyRect> = split_dirty_rect(area).collect();

    let mut next_row = area.y;
    for piece in &pieces {
        assert_eq!((piece.x, piece.width), (area.x, area.width));
        assert_eq!(piece.y, next_row);
        assert!(piece.height > 0);
        next_row += piece.height;
    }
    assert_eq!(next_row, area.y + area.height);
}

#[test]
fn a_small_rect_is_one_piece_and_unchanged() {
    let pieces: Vec<DirtyRect> = split_dirty_rect(rect(8, 16, 40, 40)).collect();

    assert_eq!(pieces, [rect(8, 16, 40, 40)]);
}

#[test]
fn a_rect_of_100_rows_at_full_width_gives_48_48_and_4() {
    let heights: Vec<u16> = split_dirty_rect(rect(0, 0, 320, 100))
        .map(|piece| piece.height)
        .collect();

    assert_eq!(heights, [48, 48, 4]);
}

#[test]
fn a_rect_without_width_or_height_gives_no_piece() {
    assert_eq!(split_dirty_rect(rect(0, 0, 0, 100)).count(), 0);
    assert_eq!(split_dirty_rect(rect(0, 0, 100, 0)).count(), 0);
    assert_eq!(split_dirty_rect(rect(0, 0, 0, 0)).count(), 0);
}

#[test]
fn a_narrow_tall_rect_is_one_piece() {
    let pieces: Vec<DirtyRect> = split_dirty_rect(rect(0, 0, 8, 480)).collect();

    assert_eq!(pieces, [rect(0, 0, 8, 480)]);
}

#[test]
fn a_rect_so_wide_that_a_tile_row_exceeds_the_limit_still_gets_pieces_of_a_tile_row() {
    let heights: Vec<u16> = split_dirty_rect(rect(0, 0, 4096, 20))
        .map(|piece| piece.height)
        .collect();

    assert_eq!(heights, [8, 8, 4]);
}

#[test]
fn pieces_of_a_rect_not_on_tile_rows_still_add_up_to_its_height() {
    for height in [1, 7, 8, 9, 47, 48, 49, 96, 97, 479, 480] {
        let total: u32 = split_dirty_rect(rect(0, 0, 320, height))
            .map(|piece| u32::from(piece.height))
            .sum();
        assert_eq!(total, u32::from(height), "height {height}");
    }
}

// ---------------------------------------------------------------------------------------------
// send_frame

#[test]
fn nothing_known_gives_a_full_redraw_of_ten_commands_that_tile_the_screen() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();

    let result = send(&mut transport, &mut last_sent, &newest);

    assert!(matches!(result, Ok(FrameSendOutcome::Finished)));
    let commands = read_commands(&transport.writes);
    assert_eq!(commands.len(), 10);
    let mut next_row = 0;
    for (area, _) in &commands {
        assert_eq!((area.x, area.width), (0, SCREEN_WIDTH));
        assert_eq!(area.y, next_row);
        next_row += area.height;
    }
    assert_eq!(next_row, SCREEN_HEIGHT);
    let pixel_bytes: usize = commands.iter().map(|(_, bytes)| bytes).sum();
    assert_eq!(pixel_bytes, FULL_FRAME_BYTES);
    assert!(last_sent.known().unwrap() == &newest);
}

#[test]
fn the_pixel_buffer_stays_within_the_limit_for_a_full_redraw() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    let mut pixels = Vec::new();

    send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &newest,
        &mut pixels,
        || false,
    )
    .unwrap();

    assert!(pixels.len() <= MAX_DIRTY_RECT_BYTES);
}

#[test]
fn a_full_redraw_on_the_simulated_screen_shows_the_frame_without_violations() {
    let screen = SimulatedScreen::new();
    let mut transport = screen.connect().unwrap();
    RevisionADriver.turn_screen_on(&mut transport).unwrap();
    RevisionADriver
        .set_brightness(&mut transport, Brightness::DEFAULT)
        .unwrap();
    let newest = changed_in(&solid_native_frame(blue()), &[rect(40, 80, 16, 16)], red());
    let mut last_sent = LastSentFrame::new();
    let mut pixels = Vec::new();

    let result = send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &newest,
        &mut pixels,
        || false,
    );

    assert!(matches!(result, Ok(FrameSendOutcome::Finished)));
    assert!(screen.picture() == newest);
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn nothing_changed_is_finished_without_a_write() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &newest).unwrap();
    let writes_before = transport.writes.len();

    let result = send(&mut transport, &mut last_sent, &newest.clone());

    assert!(matches!(result, Ok(FrameSendOutcome::Finished)));
    assert_eq!(transport.writes.len(), writes_before);
}

#[test]
fn a_40_by_40_change_is_one_command_and_3200_pixel_bytes_in_that_order() {
    let first = solid_native_frame(red());
    let area = rect(120, 200, 40, 40);
    let second = changed_in(&first, &[area], blue());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &first).unwrap();
    transport.writes.clear();

    let result = send(&mut transport, &mut last_sent, &second);

    assert!(matches!(result, Ok(FrameSendOutcome::Finished)));
    assert_eq!(
        parse_command(&transport.writes[0]).unwrap().command,
        Command::DisplayBitmap
    );
    assert_eq!(read_commands(&transport.writes), [(area, 3200)]);
    assert!(last_sent.known().unwrap() == &second);
}

#[test]
fn interrupted_during_a_full_redraw_sends_one_piece_and_stays_unknown() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    let mut pixels = Vec::new();

    let result = send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &newest,
        &mut pixels,
        || true,
    );

    assert!(matches!(result, Ok(FrameSendOutcome::Interrupted)));
    assert_eq!(read_commands(&transport.writes).len(), 1);
    assert!(last_sent.known().is_none());
    transport.writes.clear();

    let result = send(&mut transport, &mut last_sent, &newest);

    assert!(matches!(result, Ok(FrameSendOutcome::Finished)));
    assert_eq!(read_commands(&transport.writes).len(), 10);
    assert!(last_sent.known().unwrap() == &newest);
}

#[test]
fn interrupted_with_a_known_frame_the_next_call_sends_only_the_rest() {
    let first = solid_native_frame(red());
    let upper = rect(8, 8, 16, 16);
    let lower = rect(200, 400, 16, 16);
    let second = changed_in(&first, &[upper, lower], blue());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &first).unwrap();
    transport.writes.clear();
    let mut pixels = Vec::new();

    let interrupted = send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &second,
        &mut pixels,
        || true,
    );

    assert!(matches!(interrupted, Ok(FrameSendOutcome::Interrupted)));
    let mut expected_record = first.clone();
    copy_dirty_rect(&second, upper, &mut expected_record);
    assert!(last_sent.known().unwrap() == &expected_record);
    let first_pass = read_commands(&transport.writes);
    transport.writes.clear();

    let finished = send(&mut transport, &mut last_sent, &second);

    assert!(matches!(finished, Ok(FrameSendOutcome::Finished)));
    let second_pass = read_commands(&transport.writes);
    assert_eq!(first_pass, [(upper, 512)]);
    assert_eq!(second_pass, [(lower, 512)]);
    assert!(last_sent.known().unwrap() == &second);
}

#[test]
fn is_interrupted_is_not_asked_before_the_first_piece() {
    let first = solid_native_frame(red());
    let second = changed_in(&first, &[rect(120, 200, 40, 40)], blue());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &first).unwrap();
    let mut ask_count = 0;
    let mut pixels = Vec::new();

    send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &second,
        &mut pixels,
        || {
            ask_count += 1;
            false
        },
    )
    .unwrap();

    assert_eq!(ask_count, 0);
}

#[test]
fn is_interrupted_is_asked_before_every_piece_but_the_first() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    let mut ask_count = 0;
    let mut pixels = Vec::new();

    send_frame(
        &RevisionADriver,
        &mut transport,
        &mut last_sent,
        &newest,
        &mut pixels,
        || {
            ask_count += 1;
            false
        },
    )
    .unwrap();

    assert_eq!(ask_count, 9);
}

#[test]
fn a_write_error_at_the_third_write_ends_the_send_and_forgets_the_screen() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new().failing_at_write(3);
    let mut last_sent = LastSentFrame::new();

    let result = send(&mut transport, &mut last_sent, &newest);

    assert!(matches!(
        result,
        Err(ScreenDriverError::Transport(
            ScreenTransportError::Disconnected { .. }
        ))
    ));
    assert_eq!(transport.writes.len(), 3);
    assert!(last_sent.known().is_none());
}

#[test]
fn a_write_error_while_the_screen_was_known_forgets_it_and_the_next_send_is_full() {
    let first = solid_native_frame(red());
    let second = changed_in(&first, &[rect(120, 200, 40, 40)], blue());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &first).unwrap();
    assert!(last_sent.known().is_some());
    let mut failing = RecordingTransport::new().failing_at_write(2);

    let result = send(&mut failing, &mut last_sent, &second);

    assert!(result.is_err());
    assert!(last_sent.known().is_none());
    let mut fresh = RecordingTransport::new();
    send(&mut fresh, &mut last_sent, &second).unwrap();
    assert_eq!(read_commands(&fresh.writes).len(), 10);
}

#[test]
fn a_new_last_sent_frame_knows_nothing() {
    assert!(LastSentFrame::new().known().is_none());
    assert!(LastSentFrame::default().known().is_none());
}

#[test]
fn forgetting_after_a_finished_send_makes_the_next_send_a_full_redraw() {
    let newest = solid_native_frame(green());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();
    send(&mut transport, &mut last_sent, &newest).unwrap();
    assert!(last_sent.known().is_some());

    last_sent.forget();

    assert!(last_sent.known().is_none());
    transport.writes.clear();
    send(&mut transport, &mut last_sent, &newest).unwrap();
    assert_eq!(read_commands(&transport.writes).len(), 10);
}

#[test]
fn sending_never_reads_from_the_transport() {
    let newest = solid_native_frame(red());
    let mut transport = RecordingTransport::new();
    let mut last_sent = LastSentFrame::new();

    assert!(send(&mut transport, &mut last_sent, &newest).is_ok());
    assert!(transport.read_timeouts.is_empty());
}
