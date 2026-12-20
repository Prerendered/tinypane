// Replays a developer controlling the Simulated screen.

use std::ffi::OsString;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{
    BYTES_PER_PIXEL, DARK_SCREEN_METHOD, SCREEN_HEIGHT, SCREEN_VARIABLE, SCREEN_WIDTH,
    SIMULATED_SCREEN_VALUE,
};
use tinypane_core::engine::core_start::{
    CoreError, claim_data_folder, format_exit_reason, start_core_with_quit_deadline,
};
use tinypane_core::engine::simulated_screen_control::run_controlled_core;
use tinypane_core::engine::start_options::parse_start_options;
use tinypane_core::features::screen::screen_thread::ScreenHandle;
use tinypane_core::features::screen::screen_transport::ScreenTransportError;
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::simulated_screen_control::ScreenControlError;
use tinypane_core::features::screen::start_frame::build_start_frame;
use tinypane_core::platform::CorePlatform;
use tinypane_core::types::layout::Orientation;
use tinypane_core::types::screen::DarkScreenMethod;
use tinypane_core::types::start_options::StartOptions;
use tinypane_core::types::tray::TrayAction;

use crate::tools::fake_platform::build_fake_platform;
use crate::tools::fake_process_exit::FakeProcessExit;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::frame_painting::build_native_frame;
use crate::tools::log_capture::{capture_logs, install_log_capture};
use crate::tools::temp_data_folder::TempDataFolder;

/// Only stops a hang: the machine may be saturated, so nothing here asserts that something was fast.
const WAIT_LIMIT: Duration = Duration::from_secs(30);
/// So only a real hang reaches the quit deadline.
const ONE_HOUR: Duration = Duration::from_secs(3600);
const WIDTH: usize = SCREEN_WIDTH as usize;
const HEIGHT: usize = SCREEN_HEIGHT as usize;
const RGB_BYTES_PER_PIXEL: usize = 3;
const REPORT_AFTER_ONE_DRAW: &str =
    "simulated screen: 307200 pixel bytes received, 0 protocol violations";

// ---------------------------------------------------------------------------------------------
// The run: what `run_subcommand` does, with typed text as its input and fakes for Windows

struct FlowRun {
    outcome: Result<(), CoreError>,
    /// What `print_report` was given, and whether the port was open at that moment.
    report: Option<(String, bool)>,
    elapsed: Duration,
    logs: Vec<String>,
    screen: SimulatedScreen,
    tray_icon: FakeTrayIcon,
    process_exit: FakeProcessExit,
    options: StartOptions,
}

type Finished = (
    (Result<(), CoreError>, Option<(String, bool)>, Duration),
    Vec<String>,
);

/// A Core that runs on a thread of its own, which is its main thread; the test is Windows.
struct RunningFlow {
    screen: SimulatedScreen,
    screen_handle: ScreenHandle,
    tray_icon: FakeTrayIcon,
    process_exit: FakeProcessExit,
    options: StartOptions,
    finished: mpsc::Receiver<Finished>,
}

fn start_flow(folder: &TempDataFolder, arguments: &[&str]) -> RunningFlow {
    let data_folder_path = folder.path().join("data");
    let options = parse_start_options(
        arguments.iter().map(|argument| OsString::from(*argument)),
        |name| match name {
            SCREEN_VARIABLE => Some(OsString::from(SIMULATED_SCREEN_VALUE)),
            DATA_FOLDER_VARIABLE => Some(data_folder_path.clone().into_os_string()),
            _ => None,
        },
    )
    .unwrap();
    let tray_icon = FakeTrayIcon::default();
    let process_exit = FakeProcessExit::default();
    let platform = CorePlatform {
        tray_icon: Arc::new(tray_icon.clone()),
        process_exit: Arc::new(process_exit.clone()),
        ..build_fake_platform(false)
    };
    let (handles_sender, handles_receiver) = mpsc::channel();
    let (finished_sender, finished) = mpsc::channel();
    let thread_options = options.clone();
    thread::spawn(move || {
        let result = capture_logs(|| {
            let claimed =
                claim_data_folder(&thread_options, platform.data_folder_locator.as_ref()).unwrap();
            let running =
                start_core_with_quit_deadline(claimed, &thread_options, &platform, ONE_HOUR)
                    .unwrap();
            let screen = running
                .simulated_screen()
                .expect("the Core has no Simulated screen")
                .clone();
            let _ = handles_sender.send((screen.clone(), running.screen().clone()));
            let mut report = None;
            let started = Instant::now();
            let outcome =
                run_controlled_core(running, &thread_options.simulated_screen_actions, |text| {
                    report = Some((text.to_string(), screen.is_port_open()))
                });
            (outcome, report, started.elapsed())
        });
        let _ = finished_sender.send(result);
    });
    let (screen, screen_handle) = handles_receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the Core did not start in time");
    RunningFlow {
        screen,
        screen_handle,
        tray_icon,
        process_exit,
        options,
        finished,
    }
}

impl RunningFlow {
    /// Waits for `run_controlled_core` to return; fails the test after the limit.
    fn finish(self) -> FlowRun {
        let ((outcome, report, elapsed), logs) = self
            .finished
            .recv_timeout(WAIT_LIMIT)
            .expect("the run did not end in time");
        FlowRun {
            outcome,
            report,
            elapsed,
            logs,
            screen: self.screen,
            tray_icon: self.tray_icon,
            process_exit: self.process_exit,
            options: self.options,
        }
    }

    /// The Core is at rest in its message loop with the start picture drawn; the poll only looks.
    fn wait_until_at_rest(&self) {
        self.tray_icon.wait_until_added();
        self.tray_icon.wait_for_view_count(1);
        let deadline = Instant::now() + WAIT_LIMIT;
        while self.screen.pixel_bytes_received() < FULL_FRAME_BYTES {
            assert!(Instant::now() < deadline, "the start picture never came");
            thread::sleep(Duration::from_millis(1));
        }
        assert!(self.screen_handle.wait_until_idle(WAIT_LIMIT));
    }
}

fn run_flow(folder: &TempDataFolder, arguments: &[&str]) -> FlowRun {
    start_flow(folder, arguments).finish()
}

fn file_in(folder: &TempDataFolder, name: &str) -> String {
    folder.path().join(name).to_str().unwrap().to_string()
}

// ---------------------------------------------------------------------------------------------
// The pictures

/// Bit replication: the top bits of each channel are repeated in its low bits, so full red, green
/// and blue all become 0xFF. Written out again so the test does not lean on
/// the code it checks.
fn expand_with_bit_replication(word: u16) -> [u8; 3] {
    let red = (word >> 11) as u8;
    let green = ((word >> 5) & 0x3F) as u8;
    let blue = (word & 0x1F) as u8;
    [
        (red << 3) | (red >> 2),
        (green << 2) | (green >> 4),
        (blue << 3) | (blue >> 2),
    ]
}

fn expected_start_pixels() -> Vec<u8> {
    let native_frame = build_native_frame(&build_start_frame(Orientation::Portrait));
    native_frame
        .bytes()
        .as_chunks::<BYTES_PER_PIXEL>()
        .0
        .iter()
        .flat_map(|pixel| expand_with_bit_replication(u16::from_le_bytes([pixel[0], pixel[1]])))
        .collect()
}

struct DecodedPicture {
    width: u32,
    height: u32,
    color_type: png::ColorType,
    bit_depth: png::BitDepth,
    pixels: Vec<u8>,
}

fn read_picture(path: &str) -> DecodedPicture {
    let bytes = fs::read(Path::new(path)).unwrap();
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    DecodedPicture {
        width: info.width,
        height: info.height,
        color_type: info.color_type,
        bit_depth: info.bit_depth,
        pixels,
    }
}

fn read_pixel(picture: &DecodedPicture, x: usize, y: usize) -> [u8; 3] {
    let offset = (y * WIDTH + x) * RGB_BYTES_PER_PIXEL;
    picture.pixels[offset..offset + RGB_BYTES_PER_PIXEL]
        .try_into()
        .unwrap()
}

fn assert_shows_the_start_frame(path: &str) {
    let picture = read_picture(path);
    assert_eq!(
        (picture.width, picture.height),
        (u32::from(SCREEN_WIDTH), u32::from(SCREEN_HEIGHT)),
        "{path}"
    );
    assert!(
        picture.pixels == expected_start_pixels(),
        "{path} does not show the start Frame"
    );
}

fn assert_is_all_white(path: &str) {
    let picture = read_picture(path);
    assert!(
        picture.pixels.iter().all(|byte| *byte == 0xFF),
        "{path} is not all white"
    );
}

/// Pixel bytes as multiples of a Full redraw, and a backlight that tells Dark, hold only while
/// the backlight is what makes the Screen Dark.
fn assert_the_dark_screen_method_keeps_the_pixel_counts() {
    assert!(
        matches!(DARK_SCREEN_METHOD, DarkScreenMethod::BacklightOff),
        "the pixel counts of these tests assume the backlight is what makes the Screen Dark"
    );
}

// ---------------------------------------------------------------------------------------------
// The flows

#[test]
fn an_argument_saves_the_current_picture_as_a_320_by_480_png() {
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");

    let run = run_flow(
        &folder,
        &["--at", "0", "picture", &picture_path, "--at", "0", "stop"],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    let picture = read_picture(&picture_path);
    assert_eq!(
        (picture.width, picture.height),
        (u32::from(SCREEN_WIDTH), u32::from(SCREEN_HEIGHT))
    );
    assert_eq!(picture.color_type, png::ColorType::Rgb);
    assert_eq!(picture.bit_depth, png::BitDepth::Eight);
    assert_eq!(read_pixel(&picture, 0, 0), [0x63, 0x71, 0x7B]);
    assert_eq!(read_pixel(&picture, 8, 8), [0xE7, 0xEB, 0xEF]);
    assert_eq!(read_pixel(&picture, 160, 240), [0x08, 0x0C, 0x10]);
    assert_eq!(picture.pixels.len(), WIDTH * HEIGHT * RGB_BYTES_PER_PIXEL);
    assert!(picture.pixels == expected_start_pixels());
}

#[test]
fn a_picture_replaces_the_file_that_was_there() {
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");
    fs::write(&picture_path, b"an older file").unwrap();

    let run = run_flow(
        &folder,
        &["--at", "0", "picture", &picture_path, "--at", "0", "stop"],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_shows_the_start_frame(&picture_path);
}

#[test]
fn unplug_and_replug_at_chosen_times_make_the_core_draw_everything_again() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let first = file_in(&folder, "a.png");
    let second = file_in(&folder, "b.png");

    let run = run_flow(
        &folder,
        &[
            "--at", "0", "picture", &first, "--at", "0.2", "unplug", "--at", "0.2", "replug",
            "SIM2", "--at", "0.2", "picture", &second, "--at", "0.3", "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_shows_the_start_frame(&first);
    assert_shows_the_start_frame(&second);
    assert_eq!(run.screen.pixel_bytes_received(), 2 * FULL_FRAME_BYTES);
    assert!(run.elapsed >= Duration::from_millis(300));
    assert_eq!(run.screen.protocol_violations(), 0);
}

#[test]
fn an_unplug_leaves_no_screen_to_find_and_the_backlight_off() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");

    let run = run_flow(
        &folder,
        &[
            "--at",
            "0",
            "picture",
            &picture_path,
            "--at",
            "0",
            "unplug",
            "--at",
            "0",
            "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert!(matches!(
        run.screen.connect(),
        Err(ScreenTransportError::NotFound { .. })
    ));
    assert!(!run.screen.is_backlight_on());
}

#[test]
fn port_busy_with_a_replug_shows_in_the_connect_and_the_screen_stays_white() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let first = file_in(&folder, "a.png");
    let busy = file_in(&folder, "busy.png");

    let run = run_flow(
        &folder,
        &[
            "--at",
            "0",
            "picture",
            &first,
            "--at",
            "0",
            "port-busy",
            "--at",
            "0",
            "replug",
            "SIM2",
            "--at",
            "0",
            "picture",
            &busy,
            "--at",
            "0",
            "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_shows_the_start_frame(&first);
    assert_is_all_white(&busy);
    assert!(matches!(
        run.screen.connect(),
        Err(ScreenTransportError::PortBusy { ref port_name }) if port_name == "SIM2"
    ));
    assert_eq!(run.screen.pixel_bytes_received(), FULL_FRAME_BYTES);
}

#[test]
fn port_free_with_a_replug_lets_the_core_draw_the_start_frame_again() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let busy = file_in(&folder, "busy.png");
    let free = file_in(&folder, "free.png");

    let run = run_flow(
        &folder,
        &[
            "--at",
            "0",
            "port-busy",
            "--at",
            "0",
            "replug",
            "SIM2",
            "--at",
            "0",
            "picture",
            &busy,
            "--at",
            "0",
            "port-free",
            "--at",
            "0",
            "replug",
            "SIM3",
            "--at",
            "0",
            "picture",
            &free,
            "--at",
            "0",
            "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_is_all_white(&busy);
    assert_shows_the_start_frame(&free);
    assert_eq!(run.screen.protocol_violations(), 0);
}

#[test]
fn sleep_and_resume_drive_the_core_so_it_draws_everything_again() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let first = file_in(&folder, "a.png");
    let second = file_in(&folder, "b.png");

    let run = run_flow(
        &folder,
        &[
            "--at", "0", "picture", &first, "--at", "0.1", "sleep", "--at", "0.2", "resume",
            "--at", "0.2", "picture", &second, "--at", "0.2", "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_shows_the_start_frame(&second);
    assert_eq!(run.screen.pixel_bytes_received(), 2 * FULL_FRAME_BYTES);
    assert_eq!(run.screen.protocol_violations(), 0);
}

#[test]
fn a_core_that_stops_while_the_pc_sleeps_leaves_the_port_gone_until_the_resume() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");

    let run = run_flow(
        &folder,
        &[
            "--at",
            "0",
            "picture",
            &picture_path,
            "--at",
            "0",
            "sleep",
            "--at",
            "0",
            "stop",
        ],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert!(matches!(
        run.screen.connect(),
        Err(ScreenTransportError::NotFound { .. })
    ));
    run.screen.resume();
    assert!(run.screen.connect().is_ok());
    assert!(!run.screen.is_backlight_on());
    assert_eq!(run.screen.pixel_bytes_received(), FULL_FRAME_BYTES);
}

#[test]
fn stop_runs_the_real_quit() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");

    let run = run_flow(
        &folder,
        &["--at", "0", "picture", &picture_path, "--at", "0", "stop"],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert!(!run.screen.is_port_open());
    assert!(!run.screen.is_backlight_on());
    assert!(!run.tray_icon.is_added());
    assert!(run.process_exit.exits().is_empty());
    assert!(
        run.logs
            .iter()
            .any(|line| line.contains("the core has quit")),
        "{:?}",
        run.logs
    );
    let claimed_again = claim_data_folder(
        &run.options,
        build_fake_platform(false).data_folder_locator.as_ref(),
    );
    assert!(claimed_again.is_ok());
}

#[test]
fn the_counts_are_reported_after_the_quit_with_the_port_already_closed() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "a.png");

    let run = run_flow(
        &folder,
        &["--at", "0", "picture", &picture_path, "--at", "0", "stop"],
    );

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_eq!(run.report, Some((REPORT_AFTER_ONE_DRAW.to_string(), false)));
}

#[test]
fn a_run_without_any_action_reports_too_when_it_is_ended_from_the_menu() {
    assert_the_dark_screen_method_keeps_the_pixel_counts();
    let folder = TempDataFolder::create();
    let flow = start_flow(&folder, &[]);
    flow.wait_until_at_rest();

    flow.tray_icon.choose(TrayAction::Quit);
    let run = flow.finish();

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert_eq!(run.report, Some((REPORT_AFTER_ONE_DRAW.to_string(), false)));
    assert!(!run.screen.is_port_open());
    assert!(run.process_exit.exits().is_empty());
}

#[test]
fn a_quit_from_the_menu_while_a_picture_is_due_in_an_hour_ends_the_run_and_saves_nothing() {
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "never.png");
    let flow = start_flow(&folder, &["--at", "3600", "picture", &picture_path]);
    flow.wait_until_at_rest();

    flow.tray_icon.choose(TrayAction::Quit);
    let run = flow.finish();

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert!(!Path::new(&picture_path).exists());
    assert!(run.report.is_some());
    assert!(run.elapsed < ONE_HOUR);
}

#[test]
fn a_picture_that_cannot_be_saved_ends_the_run_by_itself_with_a_line_naming_the_file_and_still_reports()
 {
    let folder = TempDataFolder::create();
    let picture_path = folder
        .path()
        .join("missing folder")
        .join("a.png")
        .to_str()
        .unwrap()
        .to_string();

    let run = run_flow(&folder, &["--at", "0", "picture", &picture_path]);

    let Err(error) = &run.outcome else {
        panic!("a picture into a folder that does not exist was saved");
    };
    assert!(
        matches!(
            error,
            CoreError::ScreenControl(ScreenControlError::SavePicture { .. })
        ),
        "{error:?}"
    );
    let reason = format_exit_reason(error);
    assert!(!reason.contains('\n') && !reason.contains('\r'), "{reason}");
    assert!(reason.contains("a.png"), "{reason}");
    assert!(run.report.is_some());
    assert!(!run.screen.is_port_open());
    assert!(!run.tray_icon.is_added());
}

// ---------------------------------------------------------------------------------------------
// Actions that were never due

const CHILD_LIMIT: Duration = Duration::from_secs(120);

fn read_in_thread(mut source: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        let _ = source.read_to_string(&mut text);
        text
    })
}

/// Runs one ignored test of this file alone in a process of its own, because the control thread
/// logs on a thread the test cannot capture from, and fails with everything it printed when it ran
/// no test, failed, crashed or hung.
fn run_in_child_process(test_name: &str) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!(
            "flows::screen::simulated_screen_control_test::{test_name}"
        ))
        .args(["--ignored", "--nocapture", "--test-threads=1"])
        .env(SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = read_in_thread(child.stdout.take().unwrap());
    let stderr = read_in_thread(child.stderr.take().unwrap());
    let deadline = Instant::now() + CHILD_LIMIT;
    let exit_status = loop {
        if let Some(exit_status) = child.try_wait().unwrap() {
            break exit_status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "the child test hung and was killed\n{}\n{}",
                stdout.join().unwrap(),
                stderr.join().unwrap()
            );
        }
        thread::sleep(Duration::from_millis(50));
    };
    let (stdout, stderr) = (stdout.join().unwrap(), stderr.join().unwrap());
    assert!(
        exit_status.success(),
        "the child test failed ({exit_status})\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("test result: ok. 1 passed;"),
        "the child ran no test, or not exactly one\n{stdout}\n{stderr}"
    );
}

#[test]
fn a_quit_from_the_menu_with_a_picture_still_waiting_says_how_many_actions_were_dropped() {
    run_in_child_process("a_quit_from_the_menu_with_a_picture_still_waiting_child");
}

#[test]
#[ignore = "started by a_quit_from_the_menu_with_a_picture_still_waiting_says_how_many_actions_were_dropped"]
fn a_quit_from_the_menu_with_a_picture_still_waiting_child() {
    let lines = install_log_capture();
    let folder = TempDataFolder::create();
    let picture_path = file_in(&folder, "never.png");
    let flow = start_flow(&folder, &["--at", "3600", "picture", &picture_path]);
    flow.wait_until_at_rest();

    flow.tray_icon.choose(TrayAction::Quit);
    let run = flow.finish();

    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    assert!(!Path::new(&picture_path).exists());
    let lines = lines.lock().unwrap().clone();
    let dropped: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("INFO") && line.contains("dropped_action_count"))
        .collect();
    assert_eq!(dropped.len(), 1, "{lines:#?}");
    assert!(
        dropped[0].contains(" dropped_action_count=1"),
        "{}",
        dropped[0]
    );
}
