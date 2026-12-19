// Covers how the screen thread gets a transport and what is sent right after connecting.

use tinypane_core::constants::screen::HELLO_REPLY;
use tinypane_core::features::screen::command_packet::{parse_brightness_level, parse_command};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_connector::{ScreenConnector, prepare_screen};
use tinypane_core::features::screen::screen_driver::ScreenDriverError;
use tinypane_core::features::screen::screen_transport::ScreenTransportError;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::screen::{Brightness, Command, HelloReply};

use crate::tools::log_capture::capture_logs;
use crate::tools::recording_transport::RecordingTransport;

fn answering_transport() -> RecordingTransport {
    RecordingTransport::new().answering(&HELLO_REPLY)
}

#[test]
fn prepare_screen_says_hello_then_screen_on_then_the_brightness() {
    for percent in [0, 50, 100] {
        let brightness = Brightness::from_percent(percent).unwrap();
        let mut transport = answering_transport();

        let reply = prepare_screen(&RevisionADriver, &mut transport, brightness);

        assert!(matches!(reply, Ok(HelloReply::Answered(HELLO_REPLY))));
        assert_eq!(transport.writes.len(), 3);
        let packets: Vec<_> = transport
            .writes
            .iter()
            .map(|write| parse_command(write).unwrap())
            .collect();
        assert_eq!(packets[0].command, Command::Hello);
        assert_eq!(packets[1].command, Command::ScreenOn);
        assert_eq!(packets[2].command, Command::SetBrightness);
        assert_eq!(parse_brightness_level(packets[2].x).unwrap(), brightness);
    }
}

#[test]
fn a_silent_screen_is_a_missing_reply_and_the_other_two_commands_are_still_sent() {
    let mut transport = RecordingTransport::new();

    let (reply, _lines) =
        capture_logs(|| prepare_screen(&RevisionADriver, &mut transport, Brightness::DEFAULT));

    assert!(matches!(reply, Ok(HelloReply::Missing)));
    assert_eq!(transport.writes.len(), 3);
    assert_eq!(
        parse_command(&transport.writes[1]).unwrap().command,
        Command::ScreenOn
    );
    assert_eq!(
        parse_command(&transport.writes[2]).unwrap().command,
        Command::SetBrightness
    );
}

#[test]
fn a_write_error_at_write_1_2_or_3_stops_at_it() {
    for failing_write in 1..=3 {
        let mut transport = answering_transport().failing_at_write(failing_write);

        let result = prepare_screen(&RevisionADriver, &mut transport, Brightness::DEFAULT);

        assert!(
            matches!(
                result,
                Err(ScreenDriverError::Transport(
                    ScreenTransportError::Disconnected { .. }
                ))
            ),
            "write {failing_write}"
        );
        assert_eq!(
            transport.writes.len(),
            failing_write,
            "write {failing_write}"
        );
    }
}

#[test]
fn the_simulated_screen_as_a_connector_gives_a_working_transport() {
    let screen = SimulatedScreen::new();

    let mut transport = screen.open_transport().unwrap();

    assert!(screen.is_port_open());
    let reply = prepare_screen(&RevisionADriver, &mut *transport, Brightness::DEFAULT);
    assert!(matches!(reply, Ok(HelloReply::Answered(_))));
    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn the_simulated_screen_as_a_connector_reports_a_busy_port() {
    let screen = SimulatedScreen::new();
    screen.set_port_busy(true);

    let error = screen.open_transport().err().unwrap();

    assert!(matches!(error, ScreenTransportError::PortBusy { .. }));
}

#[test]
fn the_simulated_screen_as_a_connector_reports_an_unplugged_screen() {
    let screen = SimulatedScreen::new();
    screen.unplug();

    let error = screen.open_transport().err().unwrap();

    assert!(matches!(error, ScreenTransportError::NotFound { .. }));
}
