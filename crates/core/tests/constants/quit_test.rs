// Guards how the time a Quit may take is split between its steps.

use std::time::Duration;

use tinypane_core::constants::power::SLEEP_WAIT_LIMIT;
use tinypane_core::constants::quit::{QUIT_DEADLINE, QUIT_RESERVE};
use tinypane_core::constants::screen::{SCREEN_STOP_LIMIT, SCREEN_WRITE_TIMEOUT};
use tinypane_core::constants::tray::{CLOSE_MENU_MESSAGE, ICON_EVENT_MESSAGE, NEW_VIEW_MESSAGE};

/// What Windows gives a program without a visible window at sign-out.
const WINDOWS_SIGN_OUT_LIMIT: Duration = Duration::from_secs(5);

#[test]
fn a_quit_may_take_three_seconds_which_is_below_what_windows_gives_a_program_at_sign_out() {
    assert_eq!(QUIT_DEADLINE, Duration::from_secs(3));
    assert!(QUIT_DEADLINE < WINDOWS_SIGN_OUT_LIMIT);
}

#[test]
fn the_reserve_for_the_steps_after_the_screen_is_half_a_second_and_below_the_deadline() {
    assert_eq!(QUIT_RESERVE, Duration::from_millis(500));
    assert!(QUIT_RESERVE < QUIT_DEADLINE);
}

#[test]
fn what_is_left_for_the_screen_outlasts_a_write_and_does_not_outlast_the_stop_limit() {
    let screen_share = QUIT_DEADLINE - QUIT_RESERVE;

    assert!(screen_share > SCREEN_WRITE_TIMEOUT);
    assert!(screen_share <= SCREEN_STOP_LIMIT);
}

#[test]
fn the_wait_for_a_sleep_is_shorter_than_a_whole_quit() {
    assert!(SLEEP_WAIT_LIMIT < QUIT_DEADLINE);
}

#[test]
fn the_close_menu_message_is_its_own_message_in_the_range_windows_leaves_to_a_program() {
    assert_eq!(CLOSE_MENU_MESSAGE, 0x8003);
    assert_ne!(CLOSE_MENU_MESSAGE, NEW_VIEW_MESSAGE);
    assert_ne!(CLOSE_MENU_MESSAGE, ICON_EVENT_MESSAGE);
}
