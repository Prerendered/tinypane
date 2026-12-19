// Covers stopping the Windows message loop.

use std::io;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tinypane_core::platform::{MessageLoop, MessageLoopStopper};

const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Builds a loop on a thread of its own, lets `before_run` act on its stopper there, runs it
/// and reports whether `run` returned. A loop that never ends fails the test instead of
/// hanging it.
fn run_loop_and_wait(
    before_run: impl FnOnce(&MessageLoopStopper) + Send + 'static,
) -> io::Result<()> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let message_loop = MessageLoop::new().unwrap();
        before_run(&message_loop.stopper());
        let _ = sender.send(message_loop.run());
    });
    receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the message loop did not end")
}

#[test]
fn stop_before_run_ends_run() {
    let result = run_loop_and_wait(|stopper| stopper.stop());

    assert!(result.is_ok());
}

#[test]
fn stop_twice_ends_run() {
    let result = run_loop_and_wait(|stopper| {
        stopper.stop();
        stopper.stop();
    });

    assert!(result.is_ok());
}

#[test]
fn stop_from_another_thread_ends_run() {
    let result = run_loop_and_wait(|stopper| {
        let stopper = stopper.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            stopper.stop();
        });
    });

    assert!(result.is_ok());
}

#[test]
fn several_threads_stopping_at_once_end_run() {
    let result = run_loop_and_wait(|stopper| {
        for _ in 0..8 {
            let stopper = stopper.clone();
            thread::spawn(move || stopper.stop());
        }
    });

    assert!(result.is_ok());
}

#[test]
fn a_loop_that_was_stopped_ends_run_again() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let message_loop = MessageLoop::new().unwrap();
        message_loop.stopper().stop();
        let first = message_loop.run();
        let second = message_loop.run();
        let _ = sender.send((first.is_ok(), second.is_ok()));
    });

    let ended = receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the message loop did not end");

    assert_eq!(ended, (true, true));
}

#[test]
fn run_does_not_end_before_stop() {
    let (sender, receiver) = mpsc::channel();
    let (stopper_sender, stopper_receiver) = mpsc::channel();
    thread::spawn(move || {
        let message_loop = MessageLoop::new().unwrap();
        stopper_sender.send(message_loop.stopper()).unwrap();
        let _ = sender.send(message_loop.run());
    });
    let stopper = stopper_receiver.recv_timeout(WAIT_LIMIT).unwrap();

    let ended_early = receiver.recv_timeout(Duration::from_millis(300));

    assert!(
        ended_early.is_err(),
        "run returned before anyone stopped it"
    );
    stopper.stop();
    assert!(receiver.recv_timeout(WAIT_LIMIT).unwrap().is_ok());
}

#[test]
fn stopper_can_be_sent_to_another_thread() {
    fn assert_is_send_and_sync<T: Send + Sync + Clone>() {}

    assert_is_send_and_sync::<MessageLoopStopper>();
}
