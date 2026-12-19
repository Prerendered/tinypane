// Replays the start of the Core and changes to the picture.

use std::ffi::OsString;
use std::time::{Duration, Instant};

use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{
    SCREEN_HEIGHT, SCREEN_VARIABLE, SCREEN_WIDTH, SIMULATED_SCREEN_VALUE,
};
use tinypane_core::engine::start_options::parse_start_options;
use tinypane_core::features::screen::screen_transport::ScreenTransportError;
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::Brightness;

use crate::tools::core_harness::CoreHarness;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
/// For waits over the throttled link.
const SLOW_IDLE_LIMIT: Duration = Duration::from_secs(60);
const PUBLISH_LOOP_LIMIT: Duration = Duration::from_secs(10);

fn start_idle_core() -> CoreHarness {
    let harness = CoreHarness::start_with_simulated_screen();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness
}

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn solid_frame(value: u16) -> Frame {
    let mut frame = Frame::new(Orientation::Portrait);
    fill_frame_area(
        &mut frame,
        0,
        0,
        SCREEN_WIDTH,
        SCREEN_HEIGHT,
        Rgb565::from_bytes(value.to_le_bytes()),
    );
    frame
}

#[test]
fn starting_the_core_on_the_simulated_screen_shows_the_start_frame() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen();

    assert!(screen.is_backlight_on());
    assert_eq!(screen.brightness(), Some(Brightness::DEFAULT));
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert!(screen.picture() == build_native_frame(&build_start_frame(Orientation::Portrait)));
    assert!(screen.is_port_open());
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn the_screen_variable_selects_the_simulated_screen() {
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");
    let get_variable = |name: &str| match name {
        SCREEN_VARIABLE => Some(OsString::from(SIMULATED_SCREEN_VALUE)),
        DATA_FOLDER_VARIABLE => Some(data_folder_path.as_os_str().to_owned()),
        _ => None,
    };
    let options = parse_start_options(Vec::<OsString>::new(), get_variable).unwrap();

    let harness = CoreHarness::start(&options).unwrap();

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    let screen = harness.simulated_screen();
    assert!(screen.picture() == build_native_frame(&build_start_frame(Orientation::Portrait)));
}

#[test]
fn one_changed_40_by_40_area_sends_3200_pixel_bytes_and_the_same_frame_again_sends_nothing() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen();
    let mut frame = build_start_frame(Orientation::Portrait);
    fill_frame_area(&mut frame, 120, 200, 40, 40, Rgb565::from_rgb(255, 0, 255));
    screen.reset_counters();

    harness.screen().publish_frame(frame.clone());
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.pixel_bytes_received(), 3_200);
    assert!(screen.pixel_bytes_received() * 10 < FULL_FRAME_BYTES);
    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(screen.protocol_violations(), 0);

    harness.screen().publish_frame(frame);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert_eq!(screen.pixel_bytes_received(), 3_200);
}

#[test]
fn a_hundred_frames_faster_than_the_link_end_with_the_last_and_cost_two_frames_at_most() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen();
    let frames: Vec<Frame> = (1..=100u16).map(|index| solid_frame(index * 300)).collect();
    screen.reset_counters();
    screen.set_link_throttled(true);

    let started = Instant::now();
    for frame in &frames {
        harness.screen().publish_frame(frame.clone());
    }
    assert!(
        started.elapsed() < PUBLISH_LOOP_LIMIT,
        "publishing waited for the link"
    );
    let bytes_after_loop = screen.pixel_bytes_received();

    assert!(harness.screen().wait_until_idle(SLOW_IDLE_LIMIT));

    let last = frames.last().unwrap();
    assert!(screen.picture() == build_native_frame(last));
    let bytes_after_loop_until_idle = screen.pixel_bytes_received() - bytes_after_loop;
    assert!(
        bytes_after_loop_until_idle <= 2 * FULL_FRAME_BYTES,
        "{bytes_after_loop_until_idle} bytes came after the loop"
    );
    assert_eq!(screen.protocol_violations(), 0);
}

#[test]
fn the_engine_does_not_wait_for_a_write() {
    let harness = start_idle_core();
    harness.simulated_screen().set_link_throttled(true);
    harness.screen().publish_frame(solid_frame(0x1111));
    harness.screen().publish_frame(solid_frame(0x2222));

    let settings = build_runtime().block_on(harness.engine().get_settings());

    assert!(settings.is_ok());
    assert!(!harness.screen().wait_until_idle(Duration::ZERO));
    assert!(harness.screen().wait_until_idle(SLOW_IDLE_LIMIT));
}

#[test]
fn an_unplug_in_the_middle_of_a_full_redraw_followed_by_shut_down_ends_the_core() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    screen.set_link_throttled(true);
    harness.screen().publish_frame(solid_frame(0x3333));
    let deadline = Instant::now() + SLOW_IDLE_LIMIT;
    while screen.pixel_bytes_received() == 0 {
        assert!(Instant::now() < deadline, "no pixel arrived");
        std::thread::yield_now();
    }
    screen.unplug();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(harness.shut_down());
    });

    let result = receiver
        .recv_timeout(IDLE_LIMIT)
        .expect("shut_down did not return");

    assert!(result.is_ok());
    assert!(!screen.is_port_open());
}

#[test]
fn only_the_screen_thread_holds_a_transport_while_the_core_runs() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();

    let error = screen.connect().err().expect("the port was free");

    assert!(matches!(error, ScreenTransportError::PortBusy { .. }));
    harness.shut_down().unwrap();
    assert!(!screen.is_port_open());
    assert!(screen.connect().is_ok());
}
