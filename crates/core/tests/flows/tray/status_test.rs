// Replays changes of the Screen status up to the Tray icon.

use std::time::Duration;

use tinypane_core::types::engine::EngineMessage;
use tinypane_core::types::screen::ScreenStatus;
use tinypane_core::types::tray::{TrayAction, TrayIconVariant, TrayMenuItem};

use crate::tools::core_harness::CoreHarness;

/// Only stops a hang: the machine may be saturated.
const IDLE_LIMIT: Duration = Duration::from_secs(30);

const SIMULATED_TEXT: &str = "TinyPane — running on a simulated screen";
const SEARCHING_TEXT: &str = "TinyPane — searching for the screen";

/// What every menu is: the status line, then Quit.
fn build_menu(status_text: &str) -> [TrayMenuItem; 2] {
    [
        TrayMenuItem::StatusLine {
            label: status_text.to_string(),
        },
        TrayMenuItem::Action {
            label: "Quit TinyPane".to_string(),
            action: TrayAction::Quit,
        },
    ]
}

fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Starts a Core on the Simulated screen and waits for its first view.
fn start_core_with_first_view() -> CoreHarness {
    let harness = CoreHarness::start_with_simulated_screen();
    harness.tray_icon().wait_for_view_count(1);
    harness
}

#[test]
fn the_status_line_and_the_tooltip_show_the_screen_status() {
    let harness = CoreHarness::start_with_simulated_screen();

    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == SIMULATED_TEXT);

    assert_eq!(view.icon, TrayIconVariant::Normal);
    assert_eq!(view.menu, build_menu(SIMULATED_TEXT));
}

#[test]
fn a_start_without_a_problem_never_shows_the_problem_icon() {
    let harness = start_core_with_first_view();

    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    // The Engine handles its messages in order: when it answers, the status is handled.
    build_runtime()
        .block_on(harness.engine().get_settings())
        .unwrap();

    let views = harness.tray_icon().shown_views();
    assert_eq!(views.len(), 1, "{views:#?}");
    assert_eq!(views[0].icon, TrayIconVariant::Normal);
    assert_eq!(views[0].tooltip, SIMULATED_TEXT);
}

#[test]
fn a_busy_port_switches_to_the_problem_icon_and_back() {
    let harness = start_core_with_first_view();
    let screen = harness.simulated_screen().clone();

    screen.set_port_busy(true);
    screen.replug("COM11");

    let busy_text = "TinyPane — COM11 is in use by another program";
    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == busy_text);
    assert_eq!(view.icon, TrayIconVariant::Problem);
    assert_eq!(view.menu, build_menu(busy_text));
    screen.set_port_busy(false);
    harness.screen().request_search();
    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == SIMULATED_TEXT);
    assert_eq!(view.icon, TrayIconVariant::Normal);
}

#[test]
fn a_screen_that_is_not_found_shows_the_problem_icon_and_replugging_it_clears_it() {
    let harness = start_core_with_first_view();
    let screen = harness.simulated_screen().clone();

    screen.unplug();

    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == SEARCHING_TEXT);
    assert_eq!(view.icon, TrayIconVariant::Problem);
    assert_eq!(view.menu, build_menu(SEARCHING_TEXT));
    screen.replug("SIM2");
    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == SIMULATED_TEXT);
    assert_eq!(view.icon, TrayIconVariant::Normal);
}

#[test]
fn a_connected_screen_shows_running() {
    let harness = start_core_with_first_view();
    assert!(harness.screen().wait_until_idle(IDLE_LIMIT));
    // No test may connect a real Screen, so the status arrives as the screen thread would send it.
    build_runtime()
        .block_on(harness.engine().send(EngineMessage::ScreenStatusChanged {
            status: ScreenStatus::Connected,
        }))
        .unwrap();

    let view = harness
        .tray_icon()
        .wait_for_view(|view| view.tooltip == "TinyPane — running");

    assert_eq!(view.icon, TrayIconVariant::Normal);
    assert_eq!(view.menu, build_menu("TinyPane — running"));
}
