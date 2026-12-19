// Covers the registration that reports the Screen's USB cable being plugged in or pulled out.

use std::sync::Arc;
use std::thread;

use tinypane_core::constants::screen::{SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID};
use tinypane_core::platform::{PlugWatch, parse_plug_event};
use tinypane_core::types::screen::{PlugEvent, PlugEventHandler};

const SCREEN_LINK: &str =
    r"\\?\USB#VID_1A86&PID_5722#USB35INCHIPSV2#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";
const ARRIVAL: i32 = 0;
const REMOVAL: i32 = 1;
const REGISTRATIONS: usize = 50;

fn parse_screen_link(action: i32, link: &str) -> Option<PlugEvent> {
    parse_plug_event(action, link, SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID)
}

#[test]
fn an_arrival_of_the_screen_is_plugged_in_and_a_removal_is_unplugged() {
    assert_eq!(
        parse_screen_link(ARRIVAL, SCREEN_LINK),
        Some(PlugEvent::PluggedIn)
    );
    assert_eq!(
        parse_screen_link(REMOVAL, SCREEN_LINK),
        Some(PlugEvent::Unplugged)
    );
}

#[test]
fn the_ids_are_found_in_lower_case_too() {
    let link = SCREEN_LINK.to_lowercase();

    assert_eq!(
        parse_screen_link(ARRIVAL, &link),
        Some(PlugEvent::PluggedIn)
    );
    assert_eq!(
        parse_screen_link(REMOVAL, &link),
        Some(PlugEvent::Unplugged)
    );
}

#[test]
fn a_link_with_an_interface_number_after_the_ids_is_the_same_screen() {
    let link =
        r"\\?\USB#VID_1A86&PID_5722&MI_00#6&1b2c3d4e&0&0000#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";

    assert_eq!(parse_screen_link(ARRIVAL, link), Some(PlugEvent::PluggedIn));
    assert_eq!(parse_screen_link(REMOVAL, link), Some(PlugEvent::Unplugged));
}

#[test]
fn the_ids_to_look_for_come_from_the_caller() {
    let other_link = r"\\?\USB#VID_0403&PID_6001#A50285BI#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";

    assert_eq!(
        parse_plug_event(ARRIVAL, other_link, 0x0403, 0x6001),
        Some(PlugEvent::PluggedIn)
    );
    assert_eq!(parse_screen_link(ARRIVAL, other_link), None);
    assert_eq!(parse_plug_event(ARRIVAL, SCREEN_LINK, 0x0403, 0x6001), None);
}

#[test]
fn another_vendor_another_product_a_bluetooth_port_and_an_empty_link_are_nothing() {
    let other_product =
        r"\\?\USB#VID_1A86&PID_5723#USB35INCHIPSV2#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";
    let other_vendor =
        r"\\?\USB#VID_1A87&PID_5722#USB35INCHIPSV2#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";
    let bluetooth = r"\\?\BTHENUM#{00001101-0000-1000-8000-00805f9b34fb}_LOCALMFG&0000#7&1c3b8d5&0&000000000000_00000000#{86e0d1e0-8089-11d0-9ce4-08003e301f73}";

    for link in [other_product, other_vendor, bluetooth, ""] {
        assert_eq!(parse_screen_link(ARRIVAL, link), None, "{link}");
        assert_eq!(parse_screen_link(REMOVAL, link), None, "{link}");
    }
}

#[test]
fn an_action_other_than_arrival_or_removal_is_nothing() {
    for action in (2..=9).chain([-1]) {
        assert_eq!(parse_screen_link(action, SCREEN_LINK), None, "{action}");
    }
}

#[test]
fn the_real_registration_starts_and_drops_fifty_times_and_releases_its_handler() {
    for registration in 0..REGISTRATIONS {
        let handler: PlugEventHandler = Arc::new(|_| {});
        let watch =
            PlugWatch::start(SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID, Arc::clone(&handler)).unwrap();
        assert!(
            Arc::strong_count(&handler) > 1,
            "registration {registration} does not hold the handler"
        );

        if registration % 2 == 0 {
            drop(watch);
        } else {
            thread::spawn(move || drop(watch)).join().unwrap();
        }

        assert_eq!(
            Arc::strong_count(&handler),
            1,
            "registration {registration} kept the handler"
        );
    }
}

#[test]
fn two_registrations_alive_at_once_do_not_disturb_each_other() {
    let first: PlugEventHandler = Arc::new(|_| {});
    let second: PlugEventHandler = Arc::new(|_| {});

    let first_watch =
        PlugWatch::start(SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID, Arc::clone(&first)).unwrap();
    let second_watch =
        PlugWatch::start(SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID, Arc::clone(&second)).unwrap();
    drop(first_watch);

    assert_eq!(Arc::strong_count(&first), 1);
    assert!(Arc::strong_count(&second) > 1);
    drop(second_watch);
    assert_eq!(Arc::strong_count(&second), 1);
}
