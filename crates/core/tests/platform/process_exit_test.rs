// Covers ending a process at once.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use tinypane_core::platform::WindowsProcessExit;
use tinypane_core::platform::process_exit::ProcessExit;

/// Only stops a hang: the child ends itself at once.
const CHILD_LIMIT: Duration = Duration::from_secs(30);
const MARKER: &str = "the child is about to end itself";

fn read_in_thread(mut source: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        let _ = source.read_to_string(&mut text);
        text
    })
}

#[test]
fn a_process_with_a_thread_stuck_in_a_read_is_ended_at_once_with_exit_code_zero() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("platform::process_exit_test::the_child_with_a_stuck_thread_ends_itself")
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
                "the child did not end itself and was killed\n{}\n{}",
                stdout.join().unwrap(),
                stderr.join().unwrap()
            );
        }
        thread::sleep(Duration::from_millis(20));
    };
    let (stdout, stderr) = (stdout.join().unwrap(), stderr.join().unwrap());

    assert_eq!(exit_status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains(MARKER), "{stdout}\n{stderr}");
    assert!(
        !stdout.contains("test result:"),
        "the child went on to the end of its test\n{stdout}\n{stderr}"
    );
}

#[test]
#[ignore = "started by a_process_with_a_thread_stuck_in_a_read_is_ended_at_once_with_exit_code_zero"]
fn the_child_with_a_stuck_thread_ends_itself() {
    // The writer stays open, so the read never returns.
    let (mut reader, writer) = std::io::pipe().unwrap();
    thread::spawn(move || {
        let mut byte = [0u8; 1];
        let _ = reader.read(&mut byte);
    });
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{MARKER}").unwrap();
    stdout.flush().unwrap();

    WindowsProcessExit.exit_now();

    drop(writer);
    panic!("exit_now returned");
}
