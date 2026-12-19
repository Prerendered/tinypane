// Keeps the Tray icon in step with the state of the Core.

use std::sync::Arc;

use tracing::info;

use crate::features::tray::menu_model::build_tray_view;
use crate::platform::tray_icon::TrayIcon;
use crate::types::screen::ScreenStatus;
use crate::types::tray::{TrayAction, TrayState, TrayView};

/// Keeps the Tray icon showing the newest state, and only tells it about real changes.
pub struct TrayUpdater {
    tray_icon: Arc<dyn TrayIcon>,
    state: TrayState,
    shown_view: Option<TrayView>,
}

impl TrayUpdater {
    /// Shows nothing until the first status arrives.
    pub fn new(tray_icon: Arc<dyn TrayIcon>) -> TrayUpdater {
        TrayUpdater {
            tray_icon,
            state: TrayState {
                screen_status: ScreenStatus::Searching,
            },
            shown_view: None,
        }
    }

    pub fn set_screen_status(&mut self, status: ScreenStatus) {
        self.state.screen_status = status;
        self.show_current_view();
    }

    pub fn handle_tray_action(&mut self, action: TrayAction) {
        info!(?action, "chosen in the tray icon's menu");
    }

    fn show_current_view(&mut self) {
        let view = build_tray_view(&self.state);
        if self.shown_view.as_ref() == Some(&view) {
            return;
        }
        // The text can hold a port name from outside, so it is logged escaped.
        info!(text = ?view.tooltip, "the tray icon shows a new status");
        self.tray_icon.show(view.clone());
        self.shown_view = Some(view);
    }
}
