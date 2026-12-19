// Covers how the Engine handles messages, a panic included.

use std::sync::Arc;
use std::time::Duration;

use tinypane_core::engine::engine_task::{Engine, handle_messages, run_engine};
use tinypane_core::types::engine::{EngineHandle, EngineMessage, EngineStopped};
use tinypane_core::types::settings::Settings;
use tokio::sync::{mpsc, oneshot};

use crate::tools::core_harness::lock_panicking_tests;
use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::log_capture::capture_logs;

const WAIT_LIMIT: Duration = Duration::from_secs(10);

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn panic_in_one_message_is_logged_once_and_the_next_message_is_handled() {
    let _guard = lock_panicking_tests();
    let runtime = build_runtime();

    let (handled, lines) = capture_logs(|| {
        runtime.block_on(async {
            let (sender, receiver) = mpsc::channel(4);
            sender.send(1).await.unwrap();
            sender.send(2).await.unwrap();
            drop(sender);
            let mut handled = Vec::new();
            handle_messages(receiver, |message| {
                if message == 1 {
                    panic!("the first message panics");
                }
                handled.push(message);
            })
            .await;
            handled
        })
    });

    assert_eq!(handled, [2]);
    let error_lines: Vec<&String> = lines.iter().filter(|l| l.starts_with("ERROR")).collect();
    assert_eq!(error_lines.len(), 1, "{lines:?}");
}

#[test]
fn every_panicking_message_is_survived() {
    let _guard = lock_panicking_tests();
    let runtime = build_runtime();

    let (handled, lines) = capture_logs(|| {
        runtime.block_on(async {
            let (sender, receiver) = mpsc::channel(8);
            for message in 0..6 {
                sender.send(message).await.unwrap();
            }
            drop(sender);
            let mut handled = Vec::new();
            handle_messages(receiver, |message| {
                if message % 2 == 0 {
                    panic!("even messages panic");
                }
                handled.push(message);
            })
            .await;
            handled
        })
    });

    assert_eq!(handled, [1, 3, 5]);
    assert_eq!(lines.iter().filter(|l| l.starts_with("ERROR")).count(), 3);
}

#[test]
fn handle_messages_ends_when_the_last_sender_is_dropped() {
    let runtime = build_runtime();

    let result = runtime.block_on(async {
        let (sender, receiver) = mpsc::channel(4);
        sender.send(7).await.unwrap();
        drop(sender);
        let mut handled = Vec::new();
        let ended = tokio::time::timeout(
            WAIT_LIMIT,
            handle_messages(receiver, |message| handled.push(message)),
        )
        .await;
        (ended.is_ok(), handled)
    });

    assert_eq!(result, (true, vec![7]));
}

#[test]
fn handle_messages_keeps_waiting_while_a_sender_is_alive() {
    let runtime = build_runtime();

    let ended = runtime.block_on(async {
        let (sender, receiver) = mpsc::channel::<u8>(4);
        let ended = tokio::time::timeout(
            Duration::from_millis(100),
            handle_messages(receiver, |_| {}),
        )
        .await
        .is_ok();
        drop(sender);
        ended
    });

    assert!(!ended);
}

#[test]
fn engine_answers_get_settings_with_its_settings() {
    let mut engine = Engine::new(Settings::default(), Arc::new(FakeTrayIcon::default()));
    let (reply, mut receiver) = oneshot::channel();

    engine.handle_message(EngineMessage::GetSettings { reply });

    assert_eq!(receiver.try_recv().unwrap(), Settings::default());
}

#[test]
fn engine_ignores_a_reply_receiver_that_is_gone() {
    let mut engine = Engine::new(Settings::default(), Arc::new(FakeTrayIcon::default()));
    let (reply, receiver) = oneshot::channel();
    drop(receiver);

    let (_, lines) = capture_logs(|| engine.handle_message(EngineMessage::GetSettings { reply }));

    assert!(lines.iter().all(|line| !line.starts_with("ERROR")));
}

#[test]
fn run_engine_answers_messages_until_the_last_handle_is_dropped() {
    let runtime = build_runtime();

    let (answer, ended) = runtime.block_on(async {
        let (sender, receiver) = mpsc::channel(4);
        let handle = EngineHandle::new(sender);
        let engine_run = tokio::spawn(run_engine(
            Engine::new(Settings::default(), Arc::new(FakeTrayIcon::default())),
            receiver,
        ));
        let answer = handle.get_settings().await;
        drop(handle);
        let ended = tokio::time::timeout(WAIT_LIMIT, engine_run).await.is_ok();
        (answer, ended)
    });

    assert_eq!(answer, Ok(Settings::default()));
    assert!(ended);
}

#[test]
fn handle_reports_engine_stopped_when_the_receiver_is_gone() {
    let runtime = build_runtime();
    let (sender, receiver) = mpsc::channel(4);
    let handle = EngineHandle::new(sender);
    drop(receiver);

    let answer = runtime.block_on(handle.get_settings());

    assert_eq!(answer, Err(EngineStopped));
}

#[test]
fn send_waits_while_the_queue_is_full_and_drops_nothing() {
    let runtime = build_runtime();

    let received = runtime.block_on(async {
        let (sender, mut receiver) = mpsc::channel(1);
        let handle = EngineHandle::new(sender);
        let (first_reply, _first_receiver) = oneshot::channel();
        handle
            .send(EngineMessage::GetSettings { reply: first_reply })
            .await
            .unwrap();
        let (second_reply, _second_receiver) = oneshot::channel();
        let second_send = handle.send(EngineMessage::GetSettings {
            reply: second_reply,
        });
        let waited = tokio::time::timeout(Duration::from_millis(100), second_send).await;
        assert!(waited.is_err(), "send returned although the queue was full");
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        count
    });

    assert_eq!(received, 1);
}
