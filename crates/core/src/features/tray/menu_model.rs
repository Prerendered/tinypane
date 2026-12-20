// Turns the state of the Core into what the Tray icon shows, as plain data.

use crate::constants::tray::{
    MAX_TRAY_NAME_CHARS, QUIT_LABEL, STATUS_PORT_BUSY_SUFFIX, STATUS_PREFIX, STATUS_RUNNING,
    STATUS_SEARCHING, STATUS_SIMULATED, TRAY_NAME_DROPPED_CHARS,
};
use crate::types::screen::ScreenStatus;
use crate::types::tray::{TrayAction, TrayIconVariant, TrayMenuItem, TrayState, TrayView};

/// The tooltip and the status line carry the same text, so a user sees one story either way.
pub fn build_tray_view(state: &TrayState) -> TrayView {
    let (icon, text) = match &state.screen_status {
        ScreenStatus::Connected => (
            TrayIconVariant::Normal,
            format!("{STATUS_PREFIX}{STATUS_RUNNING}"),
        ),
        ScreenStatus::Simulated => (
            TrayIconVariant::Normal,
            format!("{STATUS_PREFIX}{STATUS_SIMULATED}"),
        ),
        ScreenStatus::Searching => (
            TrayIconVariant::Problem,
            format!("{STATUS_PREFIX}{STATUS_SEARCHING}"),
        ),
        ScreenStatus::PortBusy { port_name } => (
            TrayIconVariant::Problem,
            format!(
                "{STATUS_PREFIX}{}{STATUS_PORT_BUSY_SUFFIX}",
                format_tray_name(port_name)
            ),
        ),
    };
    TrayView {
        icon,
        menu: vec![
            TrayMenuItem::StatusLine {
                label: text.clone(),
            },
            TrayMenuItem::Action {
                label: QUIT_LABEL.to_owned(),
                action: TrayAction::Quit,
            },
        ],
        tooltip: text,
    }
}

/// Names come from outside the Core, so control characters go, and so do direction marks
/// and line separators, which could reorder the text around the name; a long name is cut.
pub fn format_tray_name(name: &str) -> String {
    let clean: Vec<char> = name
        .chars()
        .filter(|c| !c.is_control() && !TRAY_NAME_DROPPED_CHARS.contains(c))
        .collect();
    if clean.len() <= MAX_TRAY_NAME_CHARS {
        return clean.into_iter().collect();
    }
    let mut cut: String = clean[..MAX_TRAY_NAME_CHARS - 1].iter().collect();
    cut.push('…');
    cut
}
