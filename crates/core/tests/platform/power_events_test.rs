// Covers the registration with Windows for sleep and resume.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tinypane_core::platform::power_events::PowerEvents;
use tinypane_core::platform::{WindowsPowerEvents, parse_power_event};
use tinypane_core::types::power::{PowerEvent, PowerEventHandler};

const SUSPEND: u32 = 4;
const RESUME_CRITICAL: u32 = 6;
const RESUME_SUSPEND: u32 = 7;
const POWER_STATUS_CHANGE: u32 = 10;
const RESUME_AUTOMATIC: u32 = 18;
const POWER_SETTING_CHANGE: u32 = 32_787;
/// Far past every code Windows defines.
const SCANNED_CODES: u32 = 0x2_0000;

fn build_counting_handler() -> (PowerEventHandler, Arc<AtomicUsize>) {
    let call_count = Arc::new(AtomicUsize::new(0));
    let counting_calls = Arc::clone(&call_count);
    let handler: PowerEventHandler = Arc::new(move |_| {
        counting_calls.fetch_add(1, Ordering::SeqCst);
    });
    (handler, call_count)
}

#[test]
fn a_suspend_code_is_suspending() {
    assert_eq!(parse_power_event(SUSPEND), Some(PowerEvent::Suspending));
}

#[test]
fn the_three_resume_codes_are_resumed() {
    for code in [RESUME_AUTOMATIC, RESUME_SUSPEND, RESUME_CRITICAL] {
        assert_eq!(parse_power_event(code), Some(PowerEvent::Resumed), "{code}");
    }
}

#[test]
fn a_power_status_change_a_power_setting_change_and_zero_are_no_event() {
    for code in [POWER_STATUS_CHANGE, POWER_SETTING_CHANGE, 0] {
        assert_eq!(parse_power_event(code), None, "{code}");
    }
}

#[test]
fn no_other_code_is_an_event_so_a_lock_of_windows_changes_nothing() {
    let events: Vec<u32> = (0..SCANNED_CODES)
        .chain([u32::MAX, u32::MAX - 1])
        .filter(|code| parse_power_event(*code).is_some())
        .collect();

    assert_eq!(
        events,
        [SUSPEND, RESUME_CRITICAL, RESUME_SUSPEND, RESUME_AUTOMATIC]
    );
}

#[test]
fn subscribing_and_dropping_twice_in_a_row_gives_no_error() {
    let (handler, _) = build_counting_handler();

    for _ in 0..2 {
        let subscription = WindowsPowerEvents.subscribe(Arc::clone(&handler)).unwrap();
        drop(subscription);
    }
}

#[test]
fn two_subscriptions_alive_at_once_can_be_dropped_in_either_order() {
    let (handler, _) = build_counting_handler();

    let first = WindowsPowerEvents.subscribe(Arc::clone(&handler)).unwrap();
    let second = WindowsPowerEvents.subscribe(Arc::clone(&handler)).unwrap();
    drop(first);
    drop(second);
    let third = WindowsPowerEvents.subscribe(Arc::clone(&handler)).unwrap();
    let fourth = WindowsPowerEvents.subscribe(handler).unwrap();
    drop(fourth);
    drop(third);
}
