// Runs the real Core executable.

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::bring_up_test::{
    BRING_UP_TEST_ARGUMENT, REPORT_FIRST_LINE, REPORT_LAST_LINE,
};
use tinypane_core::constants::data_folder::DATA_FOLDER_VARIABLE;
use tinypane_core::constants::log::LOG_FILE_PATH;
use tinypane_core::constants::screen::{
    SCREEN_VARIABLE, SIMULATED_PORT_NAME, SIMULATED_SCREEN_VALUE,
};
use tinypane_core::engine::start_options::parse_start_options;
use tinypane_core::platform::build_platform;
use tinypane_core::types::start_options::Subcommand;

use crate::tools::temp_data_folder::TempDataFolder;

const CORE_BINARY: &str = env!("CARGO_BIN_EXE_tinypane-core");
const RETRY_LIMIT: Duration = Duration::from_secs(5);
const RUN_TO_THE_END_LIMIT: Duration = Duration::from_secs(15);

/// Kills and waits for its process when dropped, so no test leaves a Core running.
struct RunningProcess {
    child: Child,
}

impl Drop for RunningProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn is_running_with_an_admin_token() -> bool {
    let is_admin = build_platform().process_rights.is_admin().unwrap();
    eprintln!(
        "main_test: this process has {} token, so the {} case runs",
        if is_admin {
            "an administrator"
        } else {
            "a normal"
        },
        if is_admin { "admin" } else { "normal" },
    );
    is_admin
}

fn build_command(data_folder_path: &Path) -> Command {
    let mut command = Command::new(CORE_BINARY);
    command.env(DATA_FOLDER_VARIABLE, data_folder_path);
    // Set here, so no caller can start a Core on the real Screen by forgetting it.
    command.env(SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE);
    command.stdin(Stdio::null());
    command
}

/// Runs a command that must end by itself. Its streams are read on threads of their own, so a
/// full pipe cannot block it, and a process that does not end within the limit is killed and
/// fails the test.
fn run_to_the_end(mut command: Command) -> Output {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    collect_output(command.spawn().unwrap())
}

/// Like `run_to_the_end`, with `input` on the standard input, which is closed after it. A process
/// that ends before it read everything is no error.
fn run_to_the_end_with_input(mut command: Command, input: &[u8]) -> Output {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let output = collect_output(child);
    writer.join().unwrap();
    output
}

fn collect_output(mut child: Child) -> Output {
    let stdout_reader = read_in_background(child.stdout.take().unwrap());
    let stderr_reader = read_in_background(child.stderr.take().unwrap());
    let limit = Instant::now() + RUN_TO_THE_END_LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > limit {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the Core did not exit within {RUN_TO_THE_END_LIMIT:?}");
        }
        thread::sleep(Duration::from_millis(20));
    };
    Output {
        status,
        stdout: stdout_reader.join().unwrap(),
        stderr: stderr_reader.join().unwrap(),
    }
}

fn read_in_background(mut stream: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes);
        bytes
    })
}

/// Starts a Core that is meant to keep running; its standard streams go nowhere, so nothing
/// it prints can fill a pipe nobody reads.
fn start_staying_process(data_folder_path: &Path) -> RunningProcess {
    let mut command = build_command(data_folder_path);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    RunningProcess {
        child: command.spawn().unwrap(),
    }
}

fn assert_one_line(bytes: &[u8]) {
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(
        text.lines().count(),
        1,
        "expected exactly one line, got {text:?}"
    );
    assert!(
        text.ends_with('\n'),
        "the line has no line break at its end: {text:?}"
    );
}

/// Waits for the line the Core logs once it holds the instance lock and runs.
fn wait_until_the_process_holds_the_folder(data_folder_path: &Path, process: &mut RunningProcess) {
    let log_path = data_folder_path.join(LOG_FILE_PATH);
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        let log = fs::read_to_string(&log_path).unwrap_or_default();
        if log.contains("the core is running") {
            assert!(
                log.contains("is_screen_simulated=true"),
                "the Core did not log that it uses the Simulated screen: {log}"
            );
            return;
        }
        assert!(
            process.child.try_wait().unwrap().is_none(),
            "the first Core ended on its own"
        );
        assert!(
            Instant::now() < limit,
            "the first Core never logged that it runs"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn admin_token_makes_the_core_exit_with_one_line_and_open_nothing() {
    if !is_running_with_an_admin_token() {
        // A skipped case looks like a passed one, and the runners are the only place where the
        // real binary meets an admin token.
        assert!(
            std::env::var_os("GITHUB_ACTIONS").is_none(),
            "GITHUB_ACTIONS is set but the token is not an administrator one, so the admin refusal of the real binary was not tested"
        );
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");

    let output = run_to_the_end(build_command(&data_folder_path));

    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert_one_line(&output.stderr);
    assert!(!data_folder_path.exists());
}

#[test]
fn normal_token_second_core_exits_with_one_line_and_the_first_keeps_running() {
    if is_running_with_an_admin_token() {
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");
    let mut first = start_staying_process(&data_folder_path);
    wait_until_the_process_holds_the_folder(&data_folder_path, &mut first);

    // The first Core logged that it runs, so it holds the lock and the second must be refused.
    let second = run_to_the_end(build_command(&data_folder_path));

    assert!(!second.status.success());
    assert_one_line(&second.stderr);
    let stderr = String::from_utf8(second.stderr).unwrap();
    assert!(stderr.contains("already running"), "{stderr:?}");
    assert_eq!(second.stdout, b"");
    assert!(
        first.child.try_wait().unwrap().is_none(),
        "the first Core ended"
    );
}

#[test]
fn normal_token_a_new_core_starts_after_the_first_was_killed() {
    if is_running_with_an_admin_token() {
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");
    let mut first = start_staying_process(&data_folder_path);
    wait_until_the_process_holds_the_folder(&data_folder_path, &mut first);
    drop(first);

    // Windows may release the lock a moment after the process died.
    let limit = Instant::now() + RETRY_LIMIT;
    let mut started = None;
    while started.is_none() {
        let mut candidate = start_staying_process(&data_folder_path);
        thread::sleep(Duration::from_millis(500));
        if candidate.child.try_wait().unwrap().is_none() {
            started = Some(candidate);
        } else {
            assert!(
                Instant::now() < limit,
                "no new Core could start after the first was killed"
            );
        }
    }

    assert!(started.is_some());
}

#[test]
fn unknown_argument_makes_the_core_exit_with_one_line() {
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");
    let mut command = build_command(&data_folder_path);
    command.arg("--definitely-not-an-argument");

    let output = run_to_the_end(command);

    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert_one_line(&output.stderr);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("unknown argument"), "{stderr:?}");
    assert!(!data_folder_path.exists());
}

#[test]
fn unknown_argument_with_a_line_break_and_1000_characters_is_still_one_line() {
    let temp = TempDataFolder::create();
    let mut command = build_command(&temp.path().join("data"));
    command.arg(format!("--bad\nline{}", "x".repeat(1000)));

    let output = run_to_the_end(command);

    assert!(!output.status.success());
    assert_one_line(&output.stderr);
    assert!(output.stderr.len() < 300);
}

#[cfg(not(debug_assertions))]
#[test]
fn release_executable_has_the_windowless_subsystem() {
    const WINDOWS_GUI_SUBSYSTEM: u16 = 2;
    let bytes = fs::read(CORE_BINARY).unwrap();

    let header_offset = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
    let subsystem_offset = header_offset + 92;
    let subsystem = u16::from_le_bytes(
        bytes[subsystem_offset..subsystem_offset + 2]
            .try_into()
            .unwrap(),
    );

    assert_eq!(subsystem, WINDOWS_GUI_SUBSYSTEM);
}

#[test]
fn the_executable_is_a_windows_program() {
    let bytes = fs::read(CORE_BINARY).unwrap();

    let header_offset = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;

    assert_eq!(&bytes[..2], b"MZ");
    assert_eq!(&bytes[header_offset..header_offset + 4], b"PE\0\0");
}

const BRING_UP_INPUT: &[u8] = b"\n1\nq\n";

/// The only way a test starts the Bring-up test: with the variable that chooses the Simulated
/// screen, which the options parser is asked about first, so no start can open a real port.
fn build_bring_up_command(data_folder_path: &Path) -> Command {
    let get_variable = |name: &str| match name {
        SCREEN_VARIABLE => Some(OsString::from(SIMULATED_SCREEN_VALUE)),
        DATA_FOLDER_VARIABLE => Some(data_folder_path.as_os_str().to_owned()),
        _ => None,
    };
    let options =
        parse_start_options([OsString::from(BRING_UP_TEST_ARGUMENT)], get_variable).unwrap();
    assert_eq!(options.subcommand, Subcommand::BringUpTest);
    assert!(
        options.is_screen_simulated,
        "this value of {SCREEN_VARIABLE} does not choose the Simulated screen"
    );
    let mut command = build_command(data_folder_path);
    command.arg(BRING_UP_TEST_ARGUMENT);
    command
}

#[cfg(debug_assertions)]
#[test]
fn normal_token_bring_up_test_on_the_simulated_screen_prints_its_report_and_creates_nothing() {
    if is_running_with_an_admin_token() {
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");

    let output =
        run_to_the_end_with_input(build_bring_up_command(&data_folder_path), BRING_UP_INPUT);

    assert!(output.status.success(), "{:?}", output.status);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(SIMULATED_PORT_NAME), "{stdout:?}");
    assert!(
        stdout.lines().any(|line| line == REPORT_FIRST_LINE),
        "{stdout:?}"
    );
    assert!(
        stdout.lines().any(|line| line == REPORT_LAST_LINE),
        "{stdout:?}"
    );
    assert!(
        stdout.lines().any(|line| line == "Red picture: All red"),
        "{stdout:?}"
    );
    assert!(
        stdout.lines().any(|line| line == "Stopped at: Blue square"),
        "{stdout:?}"
    );
    assert_eq!(output.stderr, b"");
    assert!(!data_folder_path.exists());
}

#[test]
fn admin_token_bring_up_test_exits_with_one_line_and_prints_nothing() {
    if !is_running_with_an_admin_token() {
        assert!(
            std::env::var_os("GITHUB_ACTIONS").is_none(),
            "GITHUB_ACTIONS is set but the token is not an administrator one, so the admin refusal of the Bring-up test was not tested"
        );
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");

    let output =
        run_to_the_end_with_input(build_bring_up_command(&data_folder_path), BRING_UP_INPUT);

    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert_one_line(&output.stderr);
    assert!(!data_folder_path.exists());
}

#[cfg(not(debug_assertions))]
#[test]
fn normal_token_release_bring_up_test_refuses_in_one_line_and_asks_for_the_debug_build() {
    if is_running_with_an_admin_token() {
        return;
    }
    let temp = TempDataFolder::create();
    let data_folder_path = temp.path().join("data");

    let output =
        run_to_the_end_with_input(build_bring_up_command(&data_folder_path), BRING_UP_INPUT);

    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert_one_line(&output.stderr);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("debug build"), "{stderr:?}");
    assert!(!data_folder_path.exists());
}
