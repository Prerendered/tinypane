// Covers how the screen thread gets a transport and what is sent right after connecting.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tinypane_core::constants::screen::HELLO_REPLY;
use tinypane_core::features::screen::command_packet::{parse_brightness_level, parse_command};
use tinypane_core::features::screen::revision_a_driver::RevisionADriver;
use tinypane_core::features::screen::screen_connector::{
    ScreenConnector, SerialConnector, prepare_screen,
};
use tinypane_core::features::screen::screen_driver::ScreenDriverError;
use tinypane_core::features::screen::screen_transport::ScreenTransportError;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::screen::{
    Brightness, Command, HelloReply, PlugEvent, PlugEventHandler, ScreenStatus,
};

use crate::tools::faulty_connector::FaultyConnector;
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

/// Only stops a hang: a handler that blocks on the Simulated screen's lock would never return.
const HANDLER_LIMIT: Duration = Duration::from_secs(30);

type SeenEvents = Arc<Mutex<Vec<PlugEvent>>>;

fn build_recording_handler() -> (PlugEventHandler, SeenEvents) {
    let seen: SeenEvents = Arc::new(Mutex::new(Vec::new()));
    let handler: PlugEventHandler = {
        let seen = Arc::clone(&seen);
        Arc::new(move |event| seen.lock().unwrap().push(event))
    };
    (handler, seen)
}

fn take_events(seen: &SeenEvents) -> Vec<PlugEvent> {
    std::mem::take(&mut *seen.lock().unwrap())
}

fn watch(screen: &SimulatedScreen) -> SeenEvents {
    let (handler, seen) = build_recording_handler();
    assert!(screen.watch_plug_events(handler).unwrap().is_none());
    seen
}

#[test]
fn the_connected_status_is_simulated_for_the_simulated_screen_and_connected_for_the_real_one() {
    assert_eq!(
        SimulatedScreen::new().connected_status(),
        ScreenStatus::Simulated
    );
    assert_eq!(SerialConnector.connected_status(), ScreenStatus::Connected);
}

#[test]
fn an_unplug_is_reported_as_unplugged() {
    let screen = SimulatedScreen::new();
    let seen = watch(&screen);

    screen.unplug();

    assert_eq!(take_events(&seen), [PlugEvent::Unplugged]);
}

#[test]
fn a_replug_is_reported_as_unplugged_then_plugged_in() {
    let screen = SimulatedScreen::new();
    let seen = watch(&screen);

    screen.replug("SIM2");

    assert_eq!(
        take_events(&seen),
        [PlugEvent::Unplugged, PlugEvent::PluggedIn]
    );
}

#[test]
fn a_replug_of_a_screen_that_was_unplugged_already_reports_both_events_too() {
    let screen = SimulatedScreen::new();
    screen.unplug();
    let seen = watch(&screen);

    screen.replug("SIM2");

    assert_eq!(
        take_events(&seen),
        [PlugEvent::Unplugged, PlugEvent::PluggedIn]
    );
}

#[test]
fn sleep_resume_and_a_busy_port_report_nothing() {
    let screen = SimulatedScreen::new();
    let seen = watch(&screen);

    screen.sleep();
    screen.resume();
    screen.set_port_busy(true);
    screen.set_port_busy(false);

    assert_eq!(take_events(&seen), []);
}

#[test]
fn a_second_handler_replaces_the_first() {
    let screen = SimulatedScreen::new();
    let first = watch(&screen);
    let second = watch(&screen);

    screen.unplug();

    assert_eq!(take_events(&first), []);
    assert_eq!(take_events(&second), [PlugEvent::Unplugged]);
}

#[test]
fn a_handler_set_on_one_clone_hears_the_events_of_another() {
    let screen = SimulatedScreen::new();
    let seen = watch(&screen.clone());

    screen.replug("SIM2");

    assert_eq!(
        take_events(&seen),
        [PlugEvent::Unplugged, PlugEvent::PluggedIn]
    );
}

#[test]
fn a_handler_that_asks_the_screen_for_its_port_does_not_deadlock() {
    let screen = SimulatedScreen::new();
    let transport = screen.connect().unwrap();
    assert!(screen.is_port_open());
    let (sender, receiver) = mpsc::channel();
    let handler: PlugEventHandler = {
        let screen = screen.clone();
        let sender = Mutex::new(sender);
        Arc::new(move |event| {
            let is_open = screen.is_port_open();
            let _ = sender.lock().unwrap().send((event, is_open));
        })
    };
    assert!(screen.watch_plug_events(handler).unwrap().is_none());

    let caller = {
        let screen = screen.clone();
        thread::spawn(move || screen.replug("SIM2"))
    };

    let (first, is_open_after_first) = receiver
        .recv_timeout(HANDLER_LIMIT)
        .expect("the handler never ran");
    let (second, _) = receiver
        .recv_timeout(HANDLER_LIMIT)
        .expect("the second event never came");
    caller.join().unwrap();
    assert_eq!(
        (first, second),
        (PlugEvent::Unplugged, PlugEvent::PluggedIn)
    );
    assert!(!is_open_after_first);
    drop(transport);
}

#[test]
fn without_a_handler_an_unplug_and_a_replug_still_work() {
    let screen = SimulatedScreen::new();

    screen.unplug();
    screen.replug("SIM2");

    assert!(screen.connect().is_ok());
}

#[test]
fn a_connector_that_keeps_the_default_watches_nothing() {
    let connector = FaultyConnector::new(5);
    let handler: PlugEventHandler = Arc::new(|_| {});

    let watch = connector.watch_plug_events(handler).unwrap();

    assert!(watch.is_none());
    assert_eq!(connector.connected_status(), ScreenStatus::Connected);
}
