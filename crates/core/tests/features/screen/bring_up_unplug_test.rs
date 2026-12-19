// Checks the drawing that goes on until the cable is pulled.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::bring_up_test::{BLUE, GREEN};
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{COMMAND_PACKET_BYTES, HELLO_REPLY, PIXEL_CHUNK_BYTES};
use tinypane_core::features::screen::bring_up_unplug::{UnplugOutcome, draw_until_unplugged};
use tinypane_core::features::screen::command_packet::pack_command;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::screen::{Command, CommandPacket};

use crate::tools::recording_transport::RecordingTransport;

const GENEROUS_LIMIT: Duration = Duration::from_secs(10);
const WRITES_PER_PICTURE: usize = 1 + FULL_FRAME_BYTES / PIXEL_CHUNK_BYTES;

fn build_hello() -> [u8; COMMAND_PACKET_BYTES] {
    pack_command(CommandPacket {
        command: Command::Hello,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
    })
}

#[test]
fn an_unplug_during_a_throttled_write_is_noticed_as_disconnected_soon_after() {
    let screen = SimulatedScreen::new();
    screen.set_link_throttled(true);
    let mut transport = screen.connect().unwrap();
    let unplugged_at = Arc::new(Mutex::new(None));
    let unplugger = {
        let screen = screen.clone();
        let unplugged_at = Arc::clone(&unplugged_at);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            *unplugged_at.lock().unwrap() = Some(Instant::now());
            screen.unplug();
        })
    };

    let outcome = draw_until_unplugged(&mut transport, Duration::from_secs(60));
    let noticed_at = Instant::now();

    unplugger.join().unwrap();
    let UnplugOutcome::Noticed {
        error,
        last_write_time,
    } = outcome
    else {
        panic!("the unplug was not noticed: {outcome:?}");
    };
    assert!(matches!(error, ScreenTransportError::Disconnected { .. }));
    assert!(last_write_time < GENEROUS_LIMIT, "{last_write_time:?}");
    let unplugged_at = unplugged_at.lock().unwrap().unwrap();
    assert!(
        noticed_at.duration_since(unplugged_at) < GENEROUS_LIMIT,
        "{:?}",
        noticed_at.duration_since(unplugged_at)
    );
}

#[test]
fn a_write_that_fails_at_once_is_noticed_without_waiting_for_the_limit() {
    let mut transport = RecordingTransport::new().failing_at_write(1);
    let start = Instant::now();

    let outcome = draw_until_unplugged(&mut transport, Duration::from_secs(60));

    assert!(matches!(outcome, UnplugOutcome::Noticed { .. }));
    assert!(start.elapsed() < GENEROUS_LIMIT);
}

#[test]
fn a_zero_limit_with_no_unplug_draws_one_whole_picture_and_leaves_the_screen_healthy() {
    let screen = SimulatedScreen::new();
    let mut transport = screen.connect().unwrap();

    let outcome = draw_until_unplugged(&mut transport, Duration::ZERO);

    assert!(
        matches!(outcome, UnplugOutcome::NotUnplugged),
        "{outcome:?}"
    );
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(screen.protocol_violations(), 0);
    drop(transport);
    let mut again = screen.connect().unwrap();
    again.write_packet(&build_hello()).unwrap();
    let mut reply = [0; COMMAND_PACKET_BYTES];
    again
        .read_reply(&mut reply, Duration::from_millis(500))
        .unwrap();
    assert_eq!(reply, HELLO_REPLY);
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn a_short_limit_stops_only_after_a_whole_picture() {
    let screen = SimulatedScreen::new();
    let mut transport = screen.connect().unwrap();

    let outcome = draw_until_unplugged(&mut transport, Duration::from_millis(50));

    assert!(
        matches!(outcome, UnplugOutcome::NotUnplugged),
        "{outcome:?}"
    );
    assert!(screen.pixel_bytes_received() >= FULL_FRAME_BYTES);
    assert_eq!(screen.pixel_bytes_received() % FULL_FRAME_BYTES, 0);
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn pictures_are_sent_in_writes_of_the_pixel_chunk_size_green_first_then_blue() {
    let mut transport = RecordingTransport::new().failing_at_write(WRITES_PER_PICTURE + 10);

    let outcome = draw_until_unplugged(&mut transport, Duration::from_secs(60));

    assert!(matches!(outcome, UnplugOutcome::Noticed { .. }));
    assert_eq!(transport.writes.len(), WRITES_PER_PICTURE + 10);
    assert_eq!(transport.writes[0].len(), COMMAND_PACKET_BYTES);
    let first_picture = &transport.writes[1..WRITES_PER_PICTURE];
    assert!(
        first_picture
            .iter()
            .all(|write| write.len() == PIXEL_CHUNK_BYTES)
    );
    assert!(
        first_picture
            .concat()
            .chunks(2)
            .all(|pixel| pixel == GREEN.to_bytes())
    );
    assert_eq!(
        transport.writes[WRITES_PER_PICTURE].len(),
        COMMAND_PACKET_BYTES
    );
    let second_picture = &transport.writes[WRITES_PER_PICTURE + 1..];
    assert!(
        second_picture
            .concat()
            .chunks(2)
            .all(|pixel| pixel == BLUE.to_bytes())
    );
}

#[test]
fn the_time_of_the_failed_write_does_not_include_the_pictures_before_it() {
    let screen = SimulatedScreen::new();
    screen.set_link_throttled(true);
    let mut transport = screen.connect().unwrap();
    let unplugger = {
        let screen = screen.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(1800));
            screen.unplug();
        })
    };

    let outcome = draw_until_unplugged(&mut transport, Duration::from_secs(60));

    unplugger.join().unwrap();
    let UnplugOutcome::Noticed {
        last_write_time, ..
    } = outcome
    else {
        panic!("the unplug was not noticed: {outcome:?}");
    };
    // A whole throttled picture takes about 1.4 s; one write takes about 20 ms.
    assert!(
        last_write_time < Duration::from_millis(1200),
        "{last_write_time:?}"
    );
}
