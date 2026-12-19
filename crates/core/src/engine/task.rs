// Starts background tasks whose panics are logged and end nothing else.

use std::future::Future;

use tracing::error;

/// Every background task starts here, so none can panic unseen.
pub fn spawn_task(name: &'static str, task: impl Future<Output = ()> + Send + 'static) {
    let task_handle = tokio::spawn(task);
    tokio::spawn(async move {
        if let Err(join_error) = task_handle.await
            && join_error.is_panic()
        {
            error!(task = name, "a background task panicked");
        }
    });
}
