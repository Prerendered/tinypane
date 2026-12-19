// Covers messages from threads that must not wait.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tinypane_core::engine::engine_poster::EnginePoster;
use tinypane_core::types::engine::{EngineHandle, EngineMessage};
use tinypane_core::types::screen::ScreenStatus;
use tokio::sync::mpsc as tokio_mpsc;

/// Only stops a hang: the machine may be saturated.
const WAIT_LIMIT: Duration = Duration::from_secs(30);
const POSTS: usize = 200;

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn numbered(number: usize) -> EngineMessage {
    EngineMessage::ScreenStatusChanged {
        status: ScreenStatus::PortBusy {
            port_name: number.to_string(),
        },
    }
}

fn number_of(message: EngineMessage) -> usize {
    match message {
        EngineMessage::ScreenStatusChanged {
            status: ScreenStatus::PortBusy { port_name },
        } => port_name.parse().unwrap(),
        other => panic!("unexpected message {other:?}"),
    }
}

/// Posts `count` numbered messages from a thread of its own and fails the test if that thread
/// does not end: a post that waited would never end here.
fn post_from_a_thread(poster: &EnginePoster, count: usize) {
    let poster = poster.clone();
    let (done_sender, done_receiver) = mpsc::channel();
    let join_handle = thread::spawn(move || {
        for number in 0..count {
            poster.post(numbered(number));
        }
        let _ = done_sender.send(());
    });
    done_receiver
        .recv_timeout(WAIT_LIMIT)
        .expect("the posting thread did not end: a post waited");
    join_handle.join().expect("the posting thread panicked");
}

#[test]
fn posting_never_waits_for_a_full_queue_and_every_message_arrives_in_order() {
    let runtime = build_runtime();
    let (sender, mut receiver) = tokio_mpsc::channel(1);
    // Fills the queue, and nobody receives while the posting goes on.
    sender.try_send(numbered(usize::MAX)).unwrap();
    let poster = EnginePoster::new(EngineHandle::new(sender), runtime.handle().clone());

    post_from_a_thread(&poster, POSTS);

    let received = runtime.block_on(async {
        let mut numbers = Vec::new();
        while numbers.len() < POSTS + 1 {
            let message = tokio::time::timeout(WAIT_LIMIT, receiver.recv())
                .await
                .expect("a posted message never arrived")
                .expect("the queue closed early");
            numbers.push(number_of(message));
        }
        numbers
    });
    let mut expected = vec![usize::MAX];
    expected.extend(0..POSTS);
    assert_eq!(received, expected);
}

#[test]
fn a_post_after_the_receiver_is_gone_neither_panics_nor_waits() {
    let runtime = build_runtime();
    let (sender, receiver) = tokio_mpsc::channel(1);
    let poster = EnginePoster::new(EngineHandle::new(sender), runtime.handle().clone());
    drop(receiver);

    post_from_a_thread(&poster, 5);

    // Lets the spawned tasks run, so a panic in one of them would show in a hang or abort.
    runtime.block_on(tokio::task::yield_now());
    runtime.block_on(tokio::task::yield_now());
}

#[test]
fn a_post_after_the_runtime_is_gone_neither_panics_nor_waits() {
    let runtime = build_runtime();
    let (sender, _receiver) = tokio_mpsc::channel(1);
    let poster = EnginePoster::new(EngineHandle::new(sender), runtime.handle().clone());
    drop(runtime);

    post_from_a_thread(&poster, 5);
}
