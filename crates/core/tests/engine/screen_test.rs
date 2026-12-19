// Covers the choice between the real and the Simulated screen.

use std::path::PathBuf;
use std::time::Duration;

use tinypane_core::engine::screen::{build_screen_connector, start_screen};
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::Brightness;
use tinypane_core::types::start_options::{StartOptions, Subcommand};

use crate::tools::frame_painting::build_native_frame;

const IDLE_LIMIT: Duration = Duration::from_secs(30);

fn build_options(is_screen_simulated: bool) -> StartOptions {
    StartOptions {
        subcommand: Subcommand::RunCore,
        data_folder_path: Some(PathBuf::from("unused")),
        is_screen_simulated,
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
    let (thread, simulated) = start_screen(&build_options(true)).unwrap();
    let simulated = simulated.expect("no Simulated screen");

    assert!(thread.handle().wait_until_idle(IDLE_LIMIT));

    assert!(simulated.is_backlight_on());
    assert_eq!(simulated.brightness(), Some(Brightness::DEFAULT));
    assert!(simulated.picture() == build_native_frame(&build_start_frame(Orientation::Portrait)));
    assert_eq!(simulated.protocol_violations(), 0);
    thread.stop();
    assert!(!simulated.is_port_open());
}
