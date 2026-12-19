// Covers background tasks that panic.

use tinypane_core::engine::task::spawn_task;
use tokio::sync::oneshot;

use crate::tools::core_harness::lock_panicking_tests;
use crate::tools::log_capture::capture_logs;

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn panicking_task_is_logged_once_with_its_name_and_other_tasks_go_on() {
    let _guard = lock_panicking_tests();
    let runtime = build_runtime();

    let (other_task_ran, lines) = capture_logs(|| {
        runtime.block_on(async {
            let (done, finished) = oneshot::channel();
            spawn_task("panicking task", async {
                panic!("this task panics");
            });
            spawn_task("other task", async move {
                let _ = done.send(());
            });
            let other_task_ran = finished.await.is_ok();
            // The task that watches the panicking one needs a few turns to see its end.
            for _ in 0..50 {
                tokio::task::yield_now().await;
            }
            other_task_ran
        })
    });

    assert!(other_task_ran);
    let error_lines: Vec<&String> = lines.iter().filter(|l| l.starts_with("ERROR")).collect();
    assert_eq!(error_lines.len(), 1, "{lines:?}");
    assert!(
        error_lines[0].contains("task=\"panicking task\""),
        "{lines:?}"
    );
}

#[test]
fn task_that_ends_normally_logs_no_error() {
    let runtime = build_runtime();

    let (_, lines) = capture_logs(|| {
        runtime.block_on(async {
            let (done, finished) = oneshot::channel();
            spawn_task("quiet task", async move {
                let _ = done.send(());
            });
            finished.await.unwrap();
            for _ in 0..50 {
                tokio::task::yield_now().await;
            }
        })
    });

    assert!(
        lines.iter().all(|line| !line.starts_with("ERROR")),
        "{lines:?}"
    );
}

#[test]
fn a_task_spawned_after_a_panic_still_runs() {
    let _guard = lock_panicking_tests();
    let runtime = build_runtime();

    let (later_task_ran, _) = capture_logs(|| {
        runtime.block_on(async {
            spawn_task("panicking task", async {
                panic!("this task panics");
            });
            for _ in 0..50 {
                tokio::task::yield_now().await;
            }
            let (done, finished) = oneshot::channel();
            spawn_task("later task", async move {
                let _ = done.send(());
            });
            finished.await.is_ok()
        })
    });

    assert!(later_task_ran);
}
