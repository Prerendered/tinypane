// How the rest of the Core talks to the Engine.

use tokio::sync::{mpsc, oneshot};

use crate::types::screen::ScreenStatus;
use crate::types::settings::Settings;
use crate::types::tray::TrayAction;

#[derive(Debug)]
pub enum EngineMessage {
    GetSettings { reply: oneshot::Sender<Settings> },
    ScreenStatusChanged { status: ScreenStatus },
    TrayActionChosen { action: TrayAction },
}

#[derive(Debug, Clone)]
pub struct EngineHandle {
    sender: mpsc::Sender<EngineMessage>,
}

impl EngineHandle {
    pub fn new(sender: mpsc::Sender<EngineMessage>) -> EngineHandle {
        EngineHandle { sender }
    }

    /// Waits while the queue is full, so a fast caller is slowed and nothing is dropped.
    pub async fn send(&self, message: EngineMessage) -> Result<(), EngineStopped> {
        self.sender.send(message).await.map_err(|_| EngineStopped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the engine has stopped")]
pub struct EngineStopped;
