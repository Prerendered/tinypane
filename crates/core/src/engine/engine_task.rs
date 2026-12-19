// The Engine itself: its state and how it handles each message.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use tokio::sync::mpsc;
use tracing::error;

use crate::engine::tray::TrayUpdater;
use crate::platform::tray_icon::TrayIcon;
use crate::types::engine::EngineMessage;
use crate::types::settings::Settings;

/// Owns the Core's mutable state; only `handle_message` touches it.
pub struct Engine {
    settings: Settings,
    tray_updater: TrayUpdater,
}

impl Engine {
    pub fn new(settings: Settings, tray_icon: Arc<dyn TrayIcon>) -> Engine {
        Engine {
            settings,
            tray_updater: TrayUpdater::new(tray_icon),
        }
    }

    /// Synchronous, so a handler can never wait for I/O.
    pub fn handle_message(&mut self, message: EngineMessage) {
        match message {
            EngineMessage::GetSettings { reply } => {
                // A caller that stopped waiting is no problem of the Engine's.
                let _ = reply.send(self.settings.clone());
            }
            EngineMessage::ScreenStatusChanged { status } => {
                self.tray_updater.set_screen_status(status);
            }
            EngineMessage::TrayActionChosen { action } => {
                self.tray_updater.handle_tray_action(action);
            }
        }
    }
}

pub async fn run_engine(mut engine: Engine, messages: mpsc::Receiver<EngineMessage>) {
    handle_messages(messages, |message| engine.handle_message(message)).await;
}

/// Runs until every sender is gone. One panicking message is logged and the next is handled.
pub async fn handle_messages<M>(
    mut messages: mpsc::Receiver<M>,
    mut handle_message: impl FnMut(M),
) {
    while let Some(message) = messages.recv().await {
        if catch_unwind(AssertUnwindSafe(|| handle_message(message))).is_err() {
            error!("a message handler panicked; the engine goes on with the next message");
        }
    }
}
