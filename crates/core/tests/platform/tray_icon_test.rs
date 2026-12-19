// Covers the text helpers of the Tray icon.

use tinypane_core::platform::tray_icon::{build_tooltip, escape_menu_label};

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
