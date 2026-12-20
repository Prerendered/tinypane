// Covers the choice between the real and the Simulated screen.

use std::path::PathBuf;
use std::time::Duration;

use tinypane_core::engine::engine_poster::EnginePoster;
use tinypane_core::engine::screen::{build_screen_connector, start_screen};
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::engine::{EngineHandle, EngineMessage};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::{Brightness, ScreenStatus};
use tinypane_core::types::start_options::{StartOptions, Subcommand};
use tokio::sync::mpsc;

use crate::tools::frame_painting::build_native_frame;
use crate::tools::log_capture::capture_logs;

const IDLE_LIMIT: Duration = Duration::from_secs(30);

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn build_options(is_screen_simulated: bool) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(PathBuf::from("unused")),
        is_screen_simulated,
        simulated_screen_actions: Vec::new(),
        ignored_screen_value: None,
    }
}

#[test]
fn the_simulated_choice_gives_a_simulated_screen_and_opens_nothing() {
    let (_connector, simulated) = build_screen_connector(true);

    let simulated = simulated.expect("no Simulated screen");

    assert!(!simulated.is_port_open());
}

#[test]
fn the_real_choice_gives_no_simulated_screen() {
    // The connector is dropped without `open_transport`: that would open the real Screen.
    let (_connector, simulated) = build_screen_connector(false);

    assert!(simulated.is_none());
}

#[test]
fn starting_the_simulated_screen_shows_the_start_frame_in_portrait() {
    let runtime = build_runtime();
    let (sender, mut receiver) = mpsc::channel(8);
    let engine_poster = EnginePoster::new(EngineHandle::new(sender), runtime.handle().clone());
    let (thread, simulated) = start_screen(&build_options(true), engine_poster, None).unwrap();
    let simulated = simulated.expect("no Simulated screen");

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    let first = runtime
        .block_on(async { tokio::time::timeout(IDLE_LIMIT, receiver.recv()).await })
        .expect("no message reached the Engine");
    assert!(
        matches!(
            first,
            Some(EngineMessage::ScreenStatusChanged {
                status: ScreenStatus::Simulated
            })
        ),
        "{first:?}"
    );

    assert!(simulated.is_backlight_on());
    assert_eq!(simulated.brightness(), Some(Brightness::DEFAULT));
    assert!(simulated.picture() == build_native_frame(&build_start_frame(Orientation::Portrait)));
    assert_eq!(simulated.protocol_violations(), 0);
    thread.stop();
    assert!(!simulated.is_port_open());
}

fn start_with_ignored_value(ignored_screen_value: Option<&str>) -> Vec<String> {
    let runtime = build_runtime();
    let (sender, _receiver) = mpsc::channel(8);
    let engine_poster = EnginePoster::new(EngineHandle::new(sender), runtime.handle().clone());
    let mut options = build_options(true);
    options.ignored_screen_value = ignored_screen_value.map(str::to_owned);

    let (started, lines) = capture_logs(|| start_screen(&options, engine_poster, None).unwrap());

    let (thread, _simulated) = started;
    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));
    thread.stop();
    lines
}

#[test]
fn an_ignored_screen_value_gives_exactly_one_warning_naming_the_variable_the_value_and_simulated() {
    let lines = start_with_ignored_value(Some("Simulated "));

    let warnings: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("WARN "))
        .collect();
    assert_eq!(warnings.len(), 1, "{lines:?}");
    assert!(warnings[0].contains("TINYPANE_SCREEN"), "{}", warnings[0]);
    assert!(warnings[0].contains("Simulated "), "{}", warnings[0]);
    assert!(warnings[0].contains("simulated"), "{}", warnings[0]);
    assert!(!warnings[0].contains('\n'));
}

#[test]
fn the_ignored_screen_value_warning_comes_before_the_screen_thread_starts() {
    let lines = start_with_ignored_value(Some("sim"));

    let warning = lines.iter().position(|line| line.starts_with("WARN "));
    let start = lines
        .iter()
        .position(|line| line.contains("the screen thread starts"));
    assert!(warning.is_some(), "{lines:?}");
    assert!(start.is_none() || warning < start, "{lines:?}");
}

#[test]
fn no_ignored_screen_value_gives_no_warning() {
    let lines = start_with_ignored_value(None);

    assert!(
        lines.iter().all(|line| !line.starts_with("WARN ")),
        "{lines:?}"
    );
}
