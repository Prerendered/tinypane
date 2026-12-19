// Sends messages to the Engine from threads that must not wait.

use crate::types::engine::{EngineHandle, EngineMessage};

/// Sends messages to the Engine from threads that must not wait: the screen thread and the main thread.
#[derive(Debug, Clone)]
pub struct EnginePoster {
    engine: EngineHandle,
    runtime: tokio::runtime::Handle,
}

impl EnginePoster {
    pub fn new(engine: EngineHandle, runtime: tokio::runtime::Handle) -> EnginePoster {
        EnginePoster { engine, runtime }
    }

    /// Returns at once; the queue's backpressure is taken by a task, not by the caller.
    ///
    /// Messages of one thread arrive in order. After the Engine has stopped nothing happens: the
    /// Core is ending.
    pub fn post(&self, message: EngineMessage) {
        let engine = self.engine.clone();
        // A message that cannot be delivered means the Engine is gone, which needs no reaction.
        drop(self.runtime.spawn(async move {
            let _ = engine.send(message).await;
        }));
    }
}
