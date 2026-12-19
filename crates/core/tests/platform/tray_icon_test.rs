// Covers the text helpers of the Tray icon, what its window messages mean and its waiting view.

use tinypane_core::constants::tray::TRAY_ICON_ID;
use tinypane_core::platform::tray_icon::{PendingView, build_tooltip, escape_menu_label};
use tinypane_core::platform::{parse_icon_event, parse_quit_request};
use tinypane_core::types::quit::QuitReason;
use tinypane_core::types::tray::{MenuPosition, TrayIconVariant, TrayView};

#[test]
fn a_short_text_is_followed_by_zeros() {
    let units = build_tooltip("abc");

    assert_eq!(units.len(), 128);
    assert_eq!(&units[..3], &[97, 98, 99]);
    assert!(units[3..].iter().all(|unit| *unit == 0));
}

#[test]
fn a_text_of_127_units_fits_with_its_closing_zero() {
    let units = build_tooltip(&"a".repeat(127));

    assert!(units[..127].iter().all(|unit| *unit == 97));
    assert_eq!(units[127], 0);
}

#[test]
fn a_text_of_128_units_is_cut_to_127_and_a_zero() {
    let units = build_tooltip(&"a".repeat(128));

    assert!(units[..127].iter().all(|unit| *unit == 97));
    assert_eq!(units[127], 0);
}

#[test]
fn a_character_of_two_units_at_the_border_is_left_out_whole() {
    let units = build_tooltip(&format!("{}😀", "a".repeat(126)));

    assert!(units[..126].iter().all(|unit| *unit == 97));
    assert_eq!(units[126], 0, "half of a character was kept");
    assert_eq!(units[127], 0);
}

#[test]
fn a_character_of_two_units_that_just_fits_is_kept() {
    let units = build_tooltip(&format!("{}😀", "a".repeat(125)));

    let expected: Vec<u16> = "😀".encode_utf16().collect();
    assert_eq!(&units[125..127], expected.as_slice());
    assert_eq!(units[127], 0);
}

#[test]
fn an_em_dash_survives() {
    let units = build_tooltip("TinyPane — running");

    let decoded = String::from_utf16(&units[..18]).unwrap();
    assert_eq!(decoded, "TinyPane — running");
    assert_eq!(units[18], 0);
}

#[test]
fn an_ampersand_is_doubled() {
    assert_eq!(escape_menu_label("A & B"), "A && B");
    assert_eq!(escape_menu_label("&&"), "&&&&");
}

#[test]
fn a_label_without_an_ampersand_is_unchanged() {
    assert_eq!(
        escape_menu_label("TinyPane — running"),
        "TinyPane — running"
    );
    assert_eq!(escape_menu_label(""), "");
}

const WM_CLOSE: u32 = 16;
const WM_QUERYENDSESSION: u32 = 17;
const WM_ENDSESSION: u32 = 22;
const WM_COMMAND: u32 = 273;
const WM_CONTEXTMENU: isize = 123;
const WM_LBUTTONUP: isize = 514;
const WM_RBUTTONUP: isize = 517;
const WM_MOUSEMOVE: isize = 512;
const WM_LBUTTONDOWN: isize = 513;
const WM_RBUTTONDOWN: isize = 516;
const NIN_SELECT: isize = 1024;
const NIN_KEYSELECT: isize = 1025;
fn icon_id() -> usize {
    usize::try_from(TRAY_ICON_ID).unwrap()
}

#[test]
fn a_session_that_ends_is_a_quit_request_and_one_for_an_installer_says_so() {
    assert_eq!(
        parse_quit_request(WM_ENDSESSION, 1, 0),
        Some(QuitReason::SessionEnd)
    );
    assert_eq!(
        parse_quit_request(WM_ENDSESSION, 1, 0x8000_0000),
        Some(QuitReason::SessionEnd)
    );
    assert_eq!(
        parse_quit_request(WM_ENDSESSION, 1, 1),
        Some(QuitReason::Installer)
    );
    assert_eq!(
        parse_quit_request(WM_ENDSESSION, 1, 0x4000_0001),
        Some(QuitReason::Installer)
    );
}

#[test]
fn a_sign_out_that_was_cancelled_is_not_a_quit_request() {
    assert_eq!(parse_quit_request(WM_ENDSESSION, 0, 0), None);
    assert_eq!(parse_quit_request(WM_ENDSESSION, 0, 1), None);
}

#[test]
fn nothing_but_an_ended_session_is_a_quit_request() {
    for message in 0..=0xFFFF_u32 {
        for wparam in [0, 1] {
            for lparam in [0, 1] {
                let request = parse_quit_request(message, wparam, lparam);

                let is_session_end = message == WM_ENDSESSION && wparam == 1;
                assert_eq!(
                    request.is_some(),
                    is_session_end,
                    "message {message}, wparam {wparam}, lparam {lparam}"
                );
            }
        }
    }
}

#[test]
fn a_close_a_query_a_command_and_the_cores_own_messages_are_not_quit_requests() {
    for message in [
        WM_CLOSE,
        WM_QUERYENDSESSION,
        WM_COMMAND,
        0x8001,
        0x8002,
        0x8003,
    ] {
        for wparam in [0, 1, usize::MAX] {
            for lparam in [0, 1, isize::MAX, isize::MIN] {
                assert_eq!(
                    parse_quit_request(message, wparam, lparam),
                    None,
                    "message {message}, wparam {wparam}, lparam {lparam}"
                );
            }
        }
    }
}

#[test]
fn the_new_click_format_gives_the_position_from_two_signed_sixteen_bit_numbers() {
    assert_eq!(
        parse_icon_event(true, 0x00C8_0064, 0x0001_0000 | WM_CONTEXTMENU),
        Some(MenuPosition::At { x: 100, y: 200 })
    );
    assert_eq!(
        parse_icon_event(true, 0xFFF9_FFFB, NIN_SELECT),
        Some(MenuPosition::At { x: -5, y: -7 })
    );
}

#[test]
fn the_new_click_format_opens_the_menu_for_a_select_by_key_as_well() {
    assert!(matches!(
        parse_icon_event(true, 0x0010_0020, NIN_KEYSELECT),
        Some(MenuPosition::At { x: 32, y: 16 })
    ));
}

#[test]
fn the_new_click_format_ignores_the_mouse_messages() {
    for lparam in [
        WM_RBUTTONUP,
        WM_LBUTTONUP,
        WM_MOUSEMOVE,
        WM_LBUTTONDOWN,
        WM_RBUTTONDOWN,
        0,
    ] {
        assert_eq!(
            parse_icon_event(true, 0x00C8_0064, lparam),
            None,
            "lparam {lparam}"
        );
    }
}

#[test]
fn the_old_click_format_opens_the_menu_at_the_pointer() {
    for lparam in [WM_RBUTTONUP, WM_LBUTTONUP, WM_CONTEXTMENU] {
        assert_eq!(
            parse_icon_event(false, icon_id(), lparam),
            Some(MenuPosition::AtPointer),
            "lparam {lparam}"
        );
    }
}

#[test]
fn the_old_click_format_ignores_another_icon_and_other_mouse_messages() {
    assert_eq!(parse_icon_event(false, 2, WM_RBUTTONUP), None);
    assert_eq!(parse_icon_event(false, icon_id(), WM_RBUTTONDOWN), None);
    assert_eq!(parse_icon_event(false, icon_id(), WM_MOUSEMOVE), None);
    assert_eq!(parse_icon_event(false, icon_id(), 0), None);
}

fn view_with(tooltip: &str) -> TrayView {
    TrayView {
        icon: TrayIconVariant::Normal,
        tooltip: tooltip.to_owned(),
        menu: Vec::new(),
    }
}

#[test]
fn a_thousand_views_are_announced_once_and_the_newest_is_taken() {
    let mut pending = PendingView::default();
    let mut announcement_count = 0;

    for number in 0..1000 {
        pending.put(view_with(&format!("view {number}")));
        if pending.start_announcement() {
            announcement_count += 1;
        }
    }

    assert_eq!(announcement_count, 1);
    assert_eq!(pending.take(), Some(view_with("view 999")));
    assert_eq!(pending.take(), None);
}

#[test]
fn a_view_put_after_the_window_took_one_is_announced_again() {
    let mut pending = PendingView::default();
    pending.put(view_with("first"));
    assert!(pending.start_announcement());
    assert_eq!(pending.take(), Some(view_with("first")));

    pending.put(view_with("second"));

    assert!(pending.start_announcement());
    assert!(!pending.start_announcement());
    assert_eq!(pending.take(), Some(view_with("second")));
}

#[test]
fn a_cancelled_announcement_is_made_again() {
    let mut pending = PendingView::default();
    pending.put(view_with("waiting"));
    assert!(pending.start_announcement());

    pending.cancel_announcement();

    assert!(pending.start_announcement());
    assert_eq!(pending.take(), Some(view_with("waiting")));
}

#[test]
fn without_a_view_there_is_nothing_to_announce_or_take() {
    let mut pending = PendingView::default();

    assert!(!pending.start_announcement());
    assert_eq!(pending.take(), None);
}
