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

const DROPPED_MARKS: [char; 14] = [
    '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}',
    '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{2028}', '\u{2029}',
];

#[test]
fn every_direction_mark_and_separator_is_dropped() {
    for mark in DROPPED_MARKS {
        let name = format!("CO{mark}M9");

        assert_eq!(format_tray_name(&name), "COM9", "U+{:04X}", mark as u32);
    }
}

#[test]
fn the_whole_range_of_embeddings_and_isolates_is_dropped() {
    for code in (0x202A..=0x202E).chain(0x2066..=0x2069) {
        let mark = char::from_u32(code).unwrap();

        assert_eq!(format_tray_name(&format!("a{mark}b")), "ab", "U+{code:04X}");
    }
}

#[test]
fn the_neighbours_of_the_dropped_ranges_stay() {
    for code in [
        0x061B, 0x061D, 0x200D, 0x2010, 0x2027, 0x202F, 0x2030, 0x2065, 0x206A,
    ] {
        let kept = char::from_u32(code).unwrap();
        let name = format!("a{kept}b");

        assert_eq!(format_tray_name(&name), name, "U+{code:04X}");
    }
}

#[test]
fn the_zero_width_joiner_stays_in_an_emoji_sequence() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";

    assert_eq!(format_tray_name(family), family);
}

#[test]
fn arabic_hebrew_chinese_and_emoji_letters_stay() {
    let name = "منفذ שער 端口 \u{1F600}";

    assert_eq!(format_tray_name(name), name);
}

#[test]
fn a_name_of_only_marks_gives_an_empty_string() {
    let name: String = DROPPED_MARKS.iter().collect();

    assert_eq!(format_tray_name(&name), "");
}

#[test]
fn marks_are_dropped_before_the_length_is_counted() {
    let name = format!(
        "{}\u{202E}\u{2066}\u{2028}{}",
        "a".repeat(20),
        "b".repeat(20)
    );

    assert_eq!(
        format_tray_name(&name),
        format!("{}{}", "a".repeat(20), "b".repeat(20))
    );
}

#[test]
fn a_long_name_with_marks_is_cut_by_its_visible_characters() {
    let name = format!("{}\u{202E}", "a\u{200F}".repeat(41));

    assert_eq!(format_tray_name(&name), format!("{}…", "a".repeat(39)));
}

#[test]
fn a_busy_port_name_with_a_right_to_left_override_gives_a_plain_tray_text() {
    let view = view_of(busy("CO\u{202E}M9\u{2028}"));

    assert_eq!(view.tooltip, "TinyPane — COM9 is in use by another program");
    assert_eq!(
        view.menu[0],
        TrayMenuItem::StatusLine {
            label: view.tooltip.clone()
        }
    );
}
