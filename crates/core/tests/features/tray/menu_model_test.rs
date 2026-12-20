// Covers what the Tray icon shows for each state.

use tinypane_core::features::tray::menu_model::{build_tray_view, format_tray_name};
use tinypane_core::types::screen::ScreenStatus;
use tinypane_core::types::tray::{TrayAction, TrayIconVariant, TrayMenuItem, TrayState};

fn view_of(status: ScreenStatus) -> tinypane_core::types::tray::TrayView {
    build_tray_view(&TrayState {
        screen_status: status,
    })
}

fn busy(port_name: &str) -> ScreenStatus {
    ScreenStatus::PortBusy {
        port_name: port_name.to_string(),
    }
}

#[test]
fn every_screen_status_has_its_icon_and_text() {
    let rows = [
        (
            ScreenStatus::Connected,
            TrayIconVariant::Normal,
            "TinyPane — running",
        ),
        (
            ScreenStatus::Simulated,
            TrayIconVariant::Normal,
            "TinyPane — running on a simulated screen",
        ),
        (
            ScreenStatus::Searching,
            TrayIconVariant::Problem,
            "TinyPane — searching for the screen",
        ),
        (
            busy("COM11"),
            TrayIconVariant::Problem,
            "TinyPane — COM11 is in use by another program",
        ),
    ];

    for (status, icon, text) in rows {
        let view = view_of(status.clone());

        assert_eq!(view.icon, icon, "{status:?}");
        assert_eq!(view.tooltip, text, "{status:?}");
    }
}

#[test]
fn the_menu_is_the_status_line_with_the_tooltips_text_and_then_quit_for_every_status() {
    for status in [
        ScreenStatus::Connected,
        ScreenStatus::Simulated,
        ScreenStatus::Searching,
        busy("COM11"),
    ] {
        let view = view_of(status.clone());

        assert_eq!(
            view.menu,
            [
                TrayMenuItem::StatusLine {
                    label: view.tooltip.clone()
                },
                TrayMenuItem::Action {
                    label: "Quit TinyPane".to_string(),
                    action: TrayAction::Quit
                }
            ],
            "{status:?}"
        );
    }
}

#[test]
fn a_name_of_forty_characters_is_unchanged() {
    let name = "a".repeat(40);

    assert_eq!(format_tray_name(&name), name);
}

#[test]
fn a_name_of_forty_one_characters_is_cut_to_thirty_nine_and_an_ellipsis() {
    let name = "a".repeat(41);

    assert_eq!(format_tray_name(&name), format!("{}…", "a".repeat(39)));
}

#[test]
fn line_break_tab_and_zero_are_dropped() {
    assert_eq!(format_tray_name("CO\nM\r9\t\0x"), "COM9x");
}

#[test]
fn control_characters_are_dropped_before_the_length_is_counted() {
    let name = format!("{}\n\n{}", "a".repeat(20), "b".repeat(20));

    assert_eq!(
        format_tray_name(&name),
        format!("{}{}", "a".repeat(20), "b".repeat(20))
    );
}

#[test]
fn characters_are_counted_not_bytes() {
    let forty = "中".repeat(40);
    let forty_one = "中".repeat(41);

    assert_eq!(format_tray_name(&forty), forty);
    assert_eq!(
        format_tray_name(&forty_one),
        format!("{}…", "中".repeat(39))
    );
}

#[test]
fn an_empty_name_stays_empty() {
    assert_eq!(format_tray_name(""), "");
}

#[test]
fn a_port_name_of_a_thousand_characters_with_line_breaks_gives_one_short_line() {
    let name = "COM\n1234567890\r\n".repeat(80);

    let view = view_of(busy(&name));

    let TrayMenuItem::StatusLine { label } = &view.menu[0] else {
        panic!("the first entry is not the status line: {view:?}");
    };
    for text in [&view.tooltip, label] {
        assert!(!text.contains(['\n', '\r']), "{text:?}");
        assert!(text.starts_with("TinyPane — COM"), "{text:?}");
        assert!(text.ends_with("… is in use by another program"), "{text:?}");
        assert!(text.chars().count() < 100, "{text:?}");
    }
    assert_eq!(view.icon, TrayIconVariant::Problem);
}
