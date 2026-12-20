// Covers the actions a developer can ask for.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{DARK_SCREEN_METHOD, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::constants::simulated_screen_control::{
    PICTURE_ACTION, PICTURE_WAIT_LIMIT, PORT_BUSY_ACTION, PORT_FREE_ACTION, REPLUG_ACTION,
    RESUME_ACTION, SLEEP_ACTION, STOP_ACTION, UNPLUG_ACTION,
};
use tinypane_core::engine::power::handle_power_event;
use tinypane_core::features::screen::picture_png::encode_picture_png;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::simulated_screen_control::{
    ScreenActionError, ScreenControlError, format_simulated_screen_report, parse_screen_action,
    perform_screen_actions,
};
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::types::frame::{Frame, Rgb565};
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::power::PowerEvent;
use tinypane_core::types::screen::DarkScreenMethod;
use tinypane_core::types::simulated_screen_control::{
    ScheduledScreenAction, SimulatedScreenAction,
};

use crate::tools::core_harness::CoreHarness;
use crate::tools::frame_painting::{build_native_frame, fill_frame_area};
use crate::tools::log_capture::capture_logs;
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated, so nothing here asserts that something was fast.
const IDLE_LIMIT: Duration = Duration::from_secs(30);
const ONE_HOUR: Duration = Duration::from_secs(3600);
const PERFORMED_MESSAGE: &str = "performed a simulated screen action";
const NOT_IDLE_WARNING: &str =
    "the screen is still being drawn; the saved picture may be incomplete";

// ---------------------------------------------------------------------------------------------
// Parsing

fn parse(arguments: &[&str]) -> Result<ScheduledScreenAction, ScreenActionError> {
    parse_screen_action(&mut arguments.iter().map(|argument| OsString::from(*argument)))
}

fn schedule(due_after: Duration, action: SimulatedScreenAction) -> ScheduledScreenAction {
    ScheduledScreenAction { due_after, action }
}

#[test]
fn each_of_the_eight_actions_parses_with_its_value() {
    let expected = [
        (
            vec!["0", PICTURE_ACTION, "a.png"],
            SimulatedScreenAction::SavePicture {
                path: PathBuf::from("a.png"),
            },
        ),
        (vec!["0", UNPLUG_ACTION], SimulatedScreenAction::Unplug),
        (
            vec!["0", REPLUG_ACTION, "SIM2"],
            SimulatedScreenAction::Replug {
                port_name: "SIM2".to_string(),
            },
        ),
        (
            vec!["0", PORT_BUSY_ACTION],
            SimulatedScreenAction::OccupyPort,
        ),
        (vec!["0", PORT_FREE_ACTION], SimulatedScreenAction::FreePort),
        (vec!["0", SLEEP_ACTION], SimulatedScreenAction::Sleep),
        (vec!["0", RESUME_ACTION], SimulatedScreenAction::Resume),
        (vec!["0", STOP_ACTION], SimulatedScreenAction::StopCore),
    ];

    for (arguments, action) in expected {
        assert_eq!(
            parse(&arguments),
            Ok(schedule(Duration::ZERO, action)),
            "{arguments:?}"
        );
    }
}

#[test]
fn seconds_are_whole_or_decimal_and_zero_works() {
    assert_eq!(
        parse(&["1.5", UNPLUG_ACTION]),
        Ok(schedule(
            Duration::from_millis(1500),
            SimulatedScreenAction::Unplug
        ))
    );
    assert_eq!(
        parse(&["1", UNPLUG_ACTION]),
        Ok(schedule(
            Duration::from_secs(1),
            SimulatedScreenAction::Unplug
        ))
    );
    assert_eq!(
        parse(&["0", UNPLUG_ACTION]),
        Ok(schedule(Duration::ZERO, SimulatedScreenAction::Unplug))
    );
    assert_eq!(
        parse(&["0.25", STOP_ACTION]),
        Ok(schedule(
            Duration::from_millis(250),
            SimulatedScreenAction::StopCore
        ))
    );
}

#[test]
fn the_arguments_after_an_action_are_left_for_the_caller() {
    let mut arguments = ["1", UNPLUG_ACTION, "--at", "2", STOP_ACTION]
        .into_iter()
        .map(OsString::from);

    parse_screen_action(&mut arguments).unwrap();

    assert_eq!(
        arguments.collect::<Vec<_>>(),
        ["--at", "2", STOP_ACTION].map(OsString::from)
    );
}

#[test]
fn the_value_of_picture_and_replug_is_taken_and_nothing_after_it() {
    let mut arguments = ["0", PICTURE_ACTION, "a.png", "--at", "0", STOP_ACTION]
        .into_iter()
        .map(OsString::from);
    parse_screen_action(&mut arguments).unwrap();
    assert_eq!(arguments.next(), Some(OsString::from("--at")));

    let mut arguments = ["0", REPLUG_ACTION, "SIM2", "--at", "0", STOP_ACTION]
        .into_iter()
        .map(OsString::from);
    parse_screen_action(&mut arguments).unwrap();
    assert_eq!(arguments.next(), Some(OsString::from("--at")));
}

#[test]
fn bad_seconds_and_a_missing_action_are_incomplete() {
    let cases: [&[&str]; 8] = [
        &["-1", UNPLUG_ACTION],
        &["NaN", UNPLUG_ACTION],
        &["inf", UNPLUG_ACTION],
        &["1e30", UNPLUG_ACTION],
        &["x", UNPLUG_ACTION],
        &["", UNPLUG_ACTION],
        &[],
        &["1"],
    ];

    for arguments in cases {
        assert_eq!(
            parse(arguments),
            Err(ScreenActionError::Incomplete),
            "{arguments:?}"
        );
    }
}

#[test]
fn an_action_word_that_is_not_known_or_in_another_case_is_unknown() {
    assert_eq!(parse(&["1", "jump"]), Err(ScreenActionError::UnknownAction));
    assert_eq!(
        parse(&["1", "Unplug"]),
        Err(ScreenActionError::UnknownAction)
    );
}

#[test]
fn a_picture_needs_a_file_name_that_ends_in_png() {
    let cases: [&[&str]; 7] = [
        &["1", PICTURE_ACTION],
        &["1", PICTURE_ACTION, "--at"],
        &["1", PICTURE_ACTION, "notes.txt"],
        &["1", PICTURE_ACTION, ""],
        &["1", PICTURE_ACTION, "png"],
        &["1", PICTURE_ACTION, "a.png.txt"],
        &["1", PICTURE_ACTION, "dir/"],
    ];

    for arguments in cases {
        assert_eq!(
            parse(arguments),
            Err(ScreenActionError::BadPicturePath),
            "{arguments:?}"
        );
    }
}

#[test]
fn a_picture_path_with_spaces_and_a_capital_extension_is_accepted_as_typed() {
    for path in [r"C:\a b\x.PNG", "a.Png", "dir/with space/x.png"] {
        assert_eq!(
            parse(&["1", PICTURE_ACTION, path]),
            Ok(schedule(
                Duration::from_secs(1),
                SimulatedScreenAction::SavePicture {
                    path: PathBuf::from(path)
                }
            )),
            "{path}"
        );
    }
}

#[test]
fn a_replug_needs_a_port_name_of_letters_and_digits() {
    let cases: [&[&str]; 6] = [
        &["1", REPLUG_ACTION],
        &["1", REPLUG_ACTION, "--at"],
        &["1", REPLUG_ACTION, ""],
        &["1", REPLUG_ACTION, "COM 7"],
        &["1", REPLUG_ACTION, "SIM-2"],
        &["1", REPLUG_ACTION, "COM\u{e9}7"],
    ];

    for arguments in cases {
        assert_eq!(
            parse(arguments),
            Err(ScreenActionError::BadPortName),
            "{arguments:?}"
        );
    }
}

#[test]
fn port_names_of_letters_and_digits_are_accepted_whatever_their_case() {
    for port_name in ["SIM2", "COM11", "a", "7", "com3"] {
        assert_eq!(
            parse(&["1", REPLUG_ACTION, port_name]),
            Ok(schedule(
                Duration::from_secs(1),
                SimulatedScreenAction::Replug {
                    port_name: port_name.to_string()
                }
            )),
            "{port_name}"
        );
    }
}

#[test]
fn every_screen_action_error_is_one_line_that_says_what_is_expected() {
    let expected = [
        (
            ScreenActionError::Incomplete,
            "--at needs a number of seconds and then an action, for example: --at 2 unplug",
        ),
        (
            ScreenActionError::UnknownAction,
            "--at knows these actions: picture <file.png>, unplug, replug <port name>, port-busy (the Core sees it at its next connect, so add a replug), port-free, sleep, resume, stop",
        ),
        (
            ScreenActionError::BadPicturePath,
            "picture needs a file name that ends in .png",
        ),
        (
            ScreenActionError::BadPortName,
            "replug needs a port name of letters and digits, for example SIM2",
        ),
        (
            ScreenActionError::RealScreen,
            "--at controls the Simulated screen only and the real Screen is in use; set TINYPANE_SCREEN=simulated or start with scripts/dev.sh",
        ),
    ];

    for (error, message) in expected {
        let text = error.to_string();
        assert_eq!(text, message);
        assert!(!text.contains('\n') && !text.contains('\r'), "{text}");
    }
}

// ---------------------------------------------------------------------------------------------
// Performing

fn start_idle_core() -> CoreHarness {
    let harness = CoreHarness::start_with_simulated_screen();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    harness
}

/// Pixel bytes as multiples of a Full redraw hold only while the backlight is what makes the
/// Screen Dark.
fn assert_the_dark_screen_method_keeps_the_pixel_counts() {
    assert!(
        matches!(DARK_SCREEN_METHOD, DarkScreenMethod::BacklightOff),
        "the pixel counts of these tests assume the backlight is what makes the Screen Dark"
    );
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

/// Lets a blocked write go on when the test ends, also when it fails first.
struct ReleaseHang(SimulatedScreen);

impl Drop for ReleaseHang {
    fn drop(&mut self) {
        self.0.set_write_hang(false);
    }
}

struct Performed {
    result: Result<(), ScreenControlError>,
    logs: Vec<String>,
    elapsed: Duration,
    stop_count: usize,
}

impl Performed {
    /// The `action` field of every line that reports a performed action, in log order.
    fn actions(&self) -> Vec<String> {
        self.logs
            .iter()
            .filter(|line| line.contains(PERFORMED_MESSAGE))
            .map(|line| {
                let start = line.find(" action=").unwrap() + " action=".len();
                let rest = &line[start..];
                rest[..rest.find(' ').unwrap_or(rest.len())].to_string()
            })
            .collect()
    }

    fn lines_of(&self, level: &str) -> Vec<&String> {
        self.logs
            .iter()
            .filter(|line| line.starts_with(level))
            .collect()
    }
}

fn perform_with(
    harness: &CoreHarness,
    actions: &[ScheduledScreenAction],
    send_power_event: impl Fn(PowerEvent),
    core_ended: &mpsc::Receiver<()>,
) -> Performed {
    let stop_count = AtomicUsize::new(0);
    let started = Instant::now();
    let (result, logs) = capture_logs(|| {
        perform_screen_actions(
            actions,
            harness.simulated_screen(),
            harness.screen(),
            send_power_event,
            || {
                stop_count.fetch_add(1, Ordering::SeqCst);
            },
            core_ended,
        )
    });
    Performed {
        result,
        logs,
        elapsed: started.elapsed(),
        stop_count: stop_count.load(Ordering::SeqCst),
    }
}

/// The Core is told of power events the way Windows tells it.
fn perform_with_the_core(harness: &CoreHarness, actions: &[ScheduledScreenAction]) -> Performed {
    let (_sender, core_ended) = mpsc::channel();
    perform_with(
        harness,
        actions,
        |event| handle_power_event(harness.screen(), event),
        &core_ended,
    )
}

fn at_zero(action: SimulatedScreenAction) -> ScheduledScreenAction {
    schedule(Duration::ZERO, action)
}

#[test]
fn actions_run_by_time_and_equal_times_in_the_order_given() {
    let harness = start_idle_core();
    let actions = [
        schedule(Duration::from_millis(200), SimulatedScreenAction::FreePort),
        schedule(
            Duration::from_millis(100),
            SimulatedScreenAction::OccupyPort,
        ),
        schedule(Duration::from_millis(100), SimulatedScreenAction::Unplug),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(performed.result.is_ok());
    assert_eq!(performed.actions(), ["OccupyPort", "Unplug", "FreePort"]);
    assert!(performed.elapsed >= Duration::from_millis(200));
}

#[test]
fn every_performed_action_logs_one_info_line_with_the_state_of_the_screen() {
    let harness = start_idle_core();

    let performed = perform_with_the_core(&harness, &[at_zero(SimulatedScreenAction::FreePort)]);

    let lines = performed.lines_of("INFO");
    assert_eq!(lines.len(), 1, "{:?}", performed.logs);
    for field in [
        " action=FreePort",
        " is_backlight_on=",
        " is_port_open=true",
        " pixel_bytes_received=",
        " protocol_violations=0",
    ] {
        assert!(lines[0].contains(field), "{field}: {}", lines[0]);
    }
}

#[test]
fn nothing_runs_after_stop_and_the_core_is_stopped_once() {
    let harness = start_idle_core();
    let actions = [
        at_zero(SimulatedScreenAction::StopCore),
        at_zero(SimulatedScreenAction::Unplug),
        at_zero(SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(performed.result.is_ok());
    assert_eq!(performed.stop_count, 1);
    assert_eq!(performed.actions(), ["StopCore"]);
    assert!(harness.simulated_screen().is_port_open());
}

#[test]
fn without_stop_the_core_is_never_stopped() {
    let harness = start_idle_core();
    let actions = [
        at_zero(SimulatedScreenAction::FreePort),
        at_zero(SimulatedScreenAction::OccupyPort),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(performed.result.is_ok());
    assert_eq!(performed.stop_count, 0);
}

#[test]
fn no_actions_return_at_once_and_stop_nothing() {
    let harness = start_idle_core();

    let performed = perform_with_the_core(&harness, &[]);

    assert!(performed.result.is_ok());
    assert_eq!(performed.stop_count, 0);
    assert!(performed.actions().is_empty());
}

#[test]
fn a_core_that_has_already_ended_gets_no_action() {
    let harness = start_idle_core();
    let (sender, core_ended) = mpsc::channel::<()>();
    drop(sender);
    let actions = [
        at_zero(SimulatedScreenAction::Unplug),
        schedule(ONE_HOUR, SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with(&harness, &actions, |_event| {}, &core_ended);

    assert!(performed.result.is_ok());
    assert!(performed.actions().is_empty());
    assert_eq!(performed.stop_count, 0);
    assert!(harness.simulated_screen().is_port_open());
}

#[test]
fn a_core_that_ends_while_an_action_is_due_in_an_hour_ends_the_wait() {
    let harness = start_idle_core();
    let (sender, core_ended) = mpsc::channel::<()>();
    let ender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(sender);
    });
    let actions = [schedule(ONE_HOUR, SimulatedScreenAction::Unplug)];

    let performed = perform_with(&harness, &actions, |_event| {}, &core_ended);

    ender.join().unwrap();
    assert!(performed.result.is_ok());
    assert!(performed.actions().is_empty());
    assert!(performed.elapsed < ONE_HOUR);
    assert!(harness.simulated_screen().is_port_open());
}

#[test]
fn an_action_due_after_a_huge_time_waits_without_a_panic() {
    let harness = start_idle_core();
    let (sender, core_ended) = mpsc::channel::<()>();
    let ender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        drop(sender);
    });
    let actions = [schedule(Duration::MAX, SimulatedScreenAction::Unplug)];

    let performed = perform_with(&harness, &actions, |_event| {}, &core_ended);

    ender.join().unwrap();
    assert!(performed.result.is_ok());
    assert!(performed.actions().is_empty());
}

#[test]
fn sleep_tells_the_core_before_the_port_goes() {
    let harness = start_idle_core();
    let (_sender, core_ended) = mpsc::channel();
    let events: Mutex<Vec<(PowerEvent, bool)>> = Mutex::new(Vec::new());
    let screen = harness.simulated_screen().clone();

    let performed = perform_with(
        &harness,
        &[at_zero(SimulatedScreenAction::Sleep)],
        |event| {
            events.lock().unwrap().push((event, screen.is_port_open()));
        },
        &core_ended,
    );

    assert!(performed.result.is_ok());
    assert_eq!(
        *events.lock().unwrap(),
        [(PowerEvent::Suspending, true)],
        "exactly one Suspending, and the port still open inside the call"
    );
    assert!(matches!(
        screen.connect(),
        Err(ScreenTransportError::NotFound { .. })
    ));
}

#[test]
fn sleep_with_the_cores_own_handler_closes_the_port_before_it_is_reported() {
    let harness = start_idle_core();

    let performed = perform_with_the_core(&harness, &[at_zero(SimulatedScreenAction::Sleep)]);

    assert!(performed.result.is_ok());
    let lines = performed.lines_of("INFO");
    let line = lines
        .iter()
        .find(|line| line.contains(" action=Sleep"))
        .unwrap_or_else(|| panic!("no INFO line of the Sleep: {:?}", performed.logs));
    assert!(line.contains(" is_port_open=false"), "{line}");
}

#[test]
fn resume_brings_the_port_back_before_it_tells_the_core() {
    let harness = start_idle_core();
    let (_sender, core_ended) = mpsc::channel();
    let screen = harness.simulated_screen().clone();
    let is_port_found_inside_resumed: Mutex<Option<bool>> = Mutex::new(None);
    let actions = [
        at_zero(SimulatedScreenAction::Sleep),
        at_zero(SimulatedScreenAction::Resume),
    ];

    let performed = perform_with(
        &harness,
        &actions,
        |event| {
            if event == PowerEvent::Resumed {
                // Closes again at once: a connection held here would make the Core's own connect busy.
                let is_gone =
                    matches!(screen.connect(), Err(ScreenTransportError::NotFound { .. }));
                *is_port_found_inside_resumed.lock().unwrap() = Some(!is_gone);
            }
            handle_power_event(harness.screen(), event);
        },
        &core_ended,
    );

    assert!(performed.result.is_ok());
    assert_eq!(*is_port_found_inside_resumed.lock().unwrap(), Some(true));
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
}

#[test]
fn a_resume_without_a_sleep_makes_the_core_connect_afresh_and_draw_everything_again() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    screen.reset_counters();

    let performed = perform_with_the_core(&harness, &[at_zero(SimulatedScreenAction::Resume)]);
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert!(performed.result.is_ok());
    assert_eq!(screen.pixel_bytes_received(), FULL_FRAME_BYTES);
    assert_eq!(screen.protocol_violations(), 0);
    assert!(screen.is_backlight_on());
    assert!(screen.picture() == build_native_frame(&build_start_frame(Orientation::Portrait)));
}

#[test]
fn port_busy_on_a_running_core_leaves_the_open_port_working() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    let frame = solid_frame(0x2222);

    let performed = perform_with_the_core(&harness, &[at_zero(SimulatedScreenAction::OccupyPort)]);
    harness.screen().publish_frame(frame.clone());
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));

    assert!(performed.result.is_ok());
    assert!(screen.is_port_open());
    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(screen.protocol_violations(), 0);
}

// ---------------------------------------------------------------------------------------------
// Saving the picture

fn save_picture(path: &std::path::Path) -> ScheduledScreenAction {
    at_zero(SimulatedScreenAction::SavePicture {
        path: path.to_path_buf(),
    })
}

#[test]
fn a_saved_picture_is_the_picture_of_the_screen_as_a_png() {
    let harness = start_idle_core();
    let folder = TempDataFolder::create();
    let path = folder.path().join("picture.png");

    let performed = perform_with_the_core(&harness, &[save_picture(&path)]);

    assert!(performed.result.is_ok());
    assert_eq!(
        fs::read(&path).unwrap(),
        encode_picture_png(&harness.simulated_screen().picture()).unwrap()
    );
}

#[test]
fn saving_a_picture_waits_for_the_core_and_replaces_an_existing_file() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    let folder = TempDataFolder::create();
    let path = folder.path().join("picture.png");
    fs::write(&path, b"an older file").unwrap();
    let frame = solid_frame(0x2222);
    let _release = ReleaseHang(screen.clone());
    screen.set_write_hang(true);
    harness.screen().publish_frame(frame.clone());
    let wait_limit = Instant::now() + IDLE_LIMIT;
    while !screen.is_write_blocked() {
        assert!(Instant::now() < wait_limit, "the write never blocked");
        thread::sleep(Duration::from_millis(1));
    }

    let saver = {
        let screen = screen.clone();
        let handle = harness.screen().clone();
        let actions = [save_picture(&path)];
        thread::spawn(move || {
            let (_sender, core_ended) = mpsc::channel();
            capture_logs(|| {
                perform_screen_actions(&actions, &screen, &handle, |_event| {}, || {}, &core_ended)
            })
            .0
        })
    };
    thread::sleep(Duration::from_millis(100));
    screen.set_write_hang(false);
    let result = saver.join().unwrap();

    assert!(result.is_ok());
    assert!(screen.picture() == build_native_frame(&frame));
    assert_eq!(
        fs::read(&path).unwrap(),
        encode_picture_png(&build_native_frame(&frame)).unwrap()
    );
}

#[test]
fn a_picture_is_saved_all_the_same_with_one_warning_when_the_write_goes_on_hanging() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    let folder = TempDataFolder::create();
    let path = folder.path().join("picture.png");
    let _release = ReleaseHang(screen.clone());
    screen.set_write_hang(true);
    harness.screen().publish_frame(solid_frame(0x2222));
    let wait_limit = Instant::now() + IDLE_LIMIT;
    while !screen.is_write_blocked() {
        assert!(Instant::now() < wait_limit, "the write never blocked");
        thread::sleep(Duration::from_millis(1));
    }

    let performed = perform_with_the_core(&harness, &[save_picture(&path)]);

    assert!(performed.result.is_ok());
    assert!(performed.elapsed >= PICTURE_WAIT_LIMIT);
    let warnings = performed.lines_of("WARN");
    assert_eq!(warnings.len(), 1, "{:?}", performed.logs);
    assert!(warnings[0].contains(NOT_IDLE_WARNING), "{}", warnings[0]);
    assert_eq!(
        fs::read(&path).unwrap(),
        encode_picture_png(&screen.picture()).unwrap()
    );
}

#[test]
fn a_picture_that_cannot_be_saved_ends_the_actions_with_an_error_naming_the_file() {
    let harness = start_idle_core();
    let folder = TempDataFolder::create();
    let path = folder.path().join("missing folder").join("picture.png");
    let actions = [
        save_picture(&path),
        at_zero(SimulatedScreenAction::Unplug),
        at_zero(SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    let Err(ScreenControlError::SavePicture {
        path: failed_path, ..
    }) = performed.result
    else {
        panic!("the picture was saved to a folder that does not exist");
    };
    assert_eq!(failed_path, path);
    assert!(!path.exists());
    assert_eq!(performed.stop_count, 0);
    assert!(harness.simulated_screen().is_port_open());
}

// ---------------------------------------------------------------------------------------------
// The report

#[test]
fn the_report_of_a_screen_that_got_nothing_counts_zero() {
    let screen = SimulatedScreen::new();

    assert_eq!(
        format_simulated_screen_report(&screen),
        "simulated screen: 0 pixel bytes received, 0 protocol violations"
    );
}

#[test]
fn the_report_of_a_core_that_drew_once_counts_one_full_frame() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let harness = start_idle_core();

    assert_eq!(
        format_simulated_screen_report(harness.simulated_screen()),
        "simulated screen: 307200 pixel bytes received, 0 protocol violations"
    );
}

#[test]
fn the_report_with_a_violation_counts_it_and_ends_with_the_last_one_on_the_same_line() {
    let screen = SimulatedScreen::new();
    let mut transport = screen.connect().ok().unwrap();

    let (_, _) = capture_logs(|| transport.write_packet(&[0; 7]).unwrap());
    let report = format_simulated_screen_report(&screen);

    assert_eq!(screen.protocol_violations(), 1);
    assert!(
        report.starts_with("simulated screen: 0 pixel bytes received, 1 protocol violation"),
        "{report}"
    );
    assert!(
        report.contains(" (last: ") && report.ends_with(')'),
        "{report}"
    );
    assert!(report.contains('7'), "{report}");
    assert!(!report.contains('\n') && !report.contains('\r'), "{report}");
}

fn report_after_one_violation() -> String {
    let screen = SimulatedScreen::new();
    let mut transport = screen.connect().ok().unwrap();
    let (_, _) = capture_logs(|| transport.write_packet(&[0; 7]).unwrap());
    assert_eq!(screen.protocol_violations(), 1);
    format_simulated_screen_report(&screen)
}

#[test]
fn exactly_one_protocol_violation_is_counted_in_the_singular() {
    let report = report_after_one_violation();

    assert!(
        report.starts_with("simulated screen: 0 pixel bytes received, 1 protocol violation "),
        "{report}"
    );
    assert!(!report.contains("1 protocol violations"), "{report}");
}

// ---------------------------------------------------------------------------------------------
// Actions that were not performed

const DROPPED_FIELD: &str = " dropped_action_count=";

impl Performed {
    /// The INFO lines that report dropped actions.
    fn dropped_lines(&self) -> Vec<&String> {
        self.logs
            .iter()
            .filter(|line| line.starts_with("INFO") && line.contains("dropped_action_count"))
            .collect()
    }

    fn assert_dropped(&self, expected: usize) {
        let lines = self.dropped_lines();
        assert_eq!(lines.len(), 1, "{:?}", self.logs);
        assert!(
            lines[0].contains(&format!("{DROPPED_FIELD}{expected}"))
                && !lines[0].contains(&format!("{DROPPED_FIELD}{expected}0")),
            "{}",
            lines[0]
        );
    }

    fn assert_nothing_dropped(&self) {
        assert!(
            self.dropped_lines().is_empty(),
            "{:?}",
            self.dropped_lines()
        );
    }
}

#[test]
fn a_core_that_ended_before_any_action_logs_the_number_of_dropped_actions_once() {
    let harness = start_idle_core();
    let (sender, core_ended) = mpsc::channel::<()>();
    drop(sender);
    let actions = [
        at_zero(SimulatedScreenAction::Unplug),
        schedule(ONE_HOUR, SimulatedScreenAction::FreePort),
        schedule(ONE_HOUR, SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with(&harness, &actions, |_event| {}, &core_ended);

    assert!(performed.result.is_ok());
    performed.assert_dropped(3);
}

#[test]
fn a_core_that_ends_after_some_actions_counts_only_the_ones_left() {
    let harness = start_idle_core();
    let screen = harness.simulated_screen().clone();
    let (sender, core_ended) = mpsc::channel::<()>();
    // Ends the Core once the first action is seen to be done, however slow the machine is.
    let ender = thread::spawn(move || {
        let limit = Instant::now() + IDLE_LIMIT;
        while screen.is_port_open() {
            assert!(Instant::now() < limit, "the unplug never came");
            thread::sleep(Duration::from_millis(1));
        }
        drop(sender);
    });
    let actions = [
        at_zero(SimulatedScreenAction::Unplug),
        schedule(ONE_HOUR, SimulatedScreenAction::FreePort),
        schedule(ONE_HOUR, SimulatedScreenAction::OccupyPort),
    ];

    let performed = perform_with(&harness, &actions, |_event| {}, &core_ended);

    ender.join().unwrap();
    assert!(performed.result.is_ok());
    assert_eq!(performed.actions(), ["Unplug"]);
    performed.assert_dropped(2);
}

#[test]
fn the_actions_after_stop_are_counted_as_dropped_in_one_line() {
    let harness = start_idle_core();
    let actions = [
        at_zero(SimulatedScreenAction::StopCore),
        at_zero(SimulatedScreenAction::Unplug),
        at_zero(SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(performed.result.is_ok());
    assert_eq!(performed.stop_count, 1);
    performed.assert_dropped(2);
}

#[test]
fn a_stop_that_is_the_last_action_drops_nothing() {
    let harness = start_idle_core();
    let actions = [
        at_zero(SimulatedScreenAction::Unplug),
        at_zero(SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(performed.result.is_ok());
    performed.assert_nothing_dropped();
}

#[test]
fn actions_that_all_ran_and_no_actions_drop_nothing() {
    let harness = start_idle_core();

    let ran = perform_with_the_core(
        &harness,
        &[
            at_zero(SimulatedScreenAction::FreePort),
            at_zero(SimulatedScreenAction::OccupyPort),
        ],
    );
    let none = perform_with_the_core(&harness, &[]);

    assert!(ran.result.is_ok() && none.result.is_ok());
    ran.assert_nothing_dropped();
    none.assert_nothing_dropped();
}

#[test]
fn a_failed_action_is_not_dropped_but_the_ones_after_it_are() {
    let harness = start_idle_core();
    let folder = TempDataFolder::create();
    let path = folder.path().join("missing folder").join("picture.png");
    let actions = [
        save_picture(&path),
        at_zero(SimulatedScreenAction::Unplug),
        at_zero(SimulatedScreenAction::StopCore),
    ];

    let performed = perform_with_the_core(&harness, &actions);

    assert!(matches!(
        performed.result,
        Err(ScreenControlError::SavePicture { .. })
    ));
    performed.assert_dropped(2);
}

#[test]
fn a_failed_action_that_is_the_last_one_drops_nothing() {
    let harness = start_idle_core();
    let folder = TempDataFolder::create();
    let path = folder.path().join("missing folder").join("picture.png");

    let performed = perform_with_the_core(&harness, &[save_picture(&path)]);

    assert!(performed.result.is_err());
    performed.assert_nothing_dropped();
}
