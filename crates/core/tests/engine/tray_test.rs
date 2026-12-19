// Covers when the Engine changes the Tray icon and what it logs.

use std::sync::Arc;

use tinypane_core::engine::engine_task::Engine;
use tinypane_core::types::engine::EngineMessage;
use tinypane_core::types::screen::ScreenStatus;
use tinypane_core::types::settings::Settings;
use tinypane_core::types::tray::{TrayAction, TrayIconVariant};
use tokio::sync::oneshot;

use crate::tools::fake_tray_icon::FakeTrayIcon;
use crate::tools::log_capture::capture_logs;

const SHOWN_LINE: &str = "the tray icon shows a new status";

fn build_engine() -> (Engine, FakeTrayIcon) {
    let tray_icon = FakeTrayIcon::default();
    let engine = Engine::new(Settings::default(), Arc::new(tray_icon.clone()));
    (engine, tray_icon)
}

fn busy(port_name: &str) -> ScreenStatus {
    ScreenStatus::PortBusy {
        port_name: port_name.to_string(),
    }
}

fn status_changed(status: ScreenStatus) -> EngineMessage {
    EngineMessage::ScreenStatusChanged { status }
}

fn shown_lines(lines: &[String]) -> Vec<&String> {
    lines
        .iter()
        .filter(|line| line.contains(SHOWN_LINE))
        .collect()
}

#[test]
fn each_status_change_shown_is_one_log_line_and_a_repeat_is_neither() {
    let (mut engine, tray_icon) = build_engine();

    let (_, lines) = capture_logs(|| {
        engine.handle_message(status_changed(busy("CO\nM9")));
        engine.handle_message(status_changed(busy("CO\nM9")));
        engine.handle_message(status_changed(ScreenStatus::Connected));
    });

    let views = tray_icon.shown_views();
    assert_eq!(views.len(), 2, "{views:#?}");
    assert_eq!(
        views[0].tooltip,
        "TinyPane — COM9 is in use by another program"
    );
    assert_eq!(views[1].tooltip, "TinyPane — running");
    let shown = shown_lines(&lines);
    assert_eq!(shown.len(), 2, "{lines:#?}");
    assert!(shown[0].starts_with("INFO "), "{shown:?}");
    assert!(
        shown[0].contains("\"TinyPane — COM9 is in use by another program\""),
        "{shown:?}"
    );
    assert!(shown[1].starts_with("INFO "), "{shown:?}");
    assert!(shown[1].contains("\"TinyPane — running\""), "{shown:?}");
    for line in &lines {
        assert!(!line.contains("\\n") && !line.contains('\n'), "{line:?}");
    }
}

#[test]
fn the_first_status_is_shown_even_if_it_is_searching() {
    let (mut engine, tray_icon) = build_engine();

    let (_, lines) =
        capture_logs(|| engine.handle_message(status_changed(ScreenStatus::Searching)));

    let views = tray_icon.shown_views();
    assert_eq!(views.len(), 1, "{views:#?}");
    assert_eq!(views[0].icon, TrayIconVariant::Problem);
    assert_eq!(views[0].tooltip, "TinyPane — searching for the screen");
    assert_eq!(shown_lines(&lines).len(), 1, "{lines:#?}");
}

#[test]
fn nothing_is_shown_before_the_first_status() {
    let (mut engine, tray_icon) = build_engine();
    let (reply, mut receiver) = oneshot::channel();

    engine.handle_message(EngineMessage::GetSettings { reply });

    assert_eq!(receiver.try_recv().unwrap(), Settings::default());
    assert!(tray_icon.shown_views().is_empty());
}

#[test]
fn a_busy_port_under_another_name_is_a_new_view() {
    let (mut engine, tray_icon) = build_engine();

    let (_, lines) = capture_logs(|| {
        engine.handle_message(status_changed(busy("COM9")));
        engine.handle_message(status_changed(busy("COM10")));
    });

    let views = tray_icon.shown_views();
    assert_eq!(views.len(), 2, "{views:#?}");
    assert!(views[0].tooltip.contains("COM9 "), "{views:#?}");
    assert!(views[1].tooltip.contains("COM10 "), "{views:#?}");
    assert_eq!(shown_lines(&lines).len(), 2, "{lines:#?}");
}

#[test]
fn a_chosen_action_is_one_log_line_and_changes_nothing_else() {
    let (mut engine, tray_icon) = build_engine();
    engine.handle_message(status_changed(ScreenStatus::Connected));
    let (reply, mut receiver) = oneshot::channel();

    let (_, lines) = capture_logs(|| {
        engine.handle_message(EngineMessage::TrayActionChosen {
            action: TrayAction::Quit,
        });
        engine.handle_message(EngineMessage::GetSettings { reply });
    });

    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert!(lines[0].starts_with("INFO "), "{lines:?}");
    assert!(
        lines[0].contains("chosen in the tray icon's menu"),
        "{lines:?}"
    );
    assert!(lines[0].contains("Quit"), "{lines:?}");
    assert_eq!(tray_icon.shown_views().len(), 1);
    assert_eq!(receiver.try_recv().unwrap(), Settings::default());
}
