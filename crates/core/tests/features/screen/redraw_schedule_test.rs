// Covers every decision that depends on time: going Dark, being lit and the Recovery redraw.

use std::time::{Duration, Instant};

use tinypane_core::constants::power::{RESUME_MERGE_WINDOW, RESUME_STATUS_GRACE};
use tinypane_core::engine::settings::calculate_recovery_interval;
use tinypane_core::features::screen::redraw_schedule::RedrawSchedule;
use tinypane_core::types::settings::Settings;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
/// Short of a window or a grace by a time no clock rounding can close.
const LITTLE: Duration = Duration::from_millis(100);

fn build_default_schedule() -> RedrawSchedule {
    RedrawSchedule::new(calculate_recovery_interval(&Settings::default()))
}

#[test]
fn the_default_interval_makes_the_next_redraw_due_exactly_sixty_minutes_after_a_full_redraw() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();

    schedule.record_full_redraw(start);

    assert_eq!(schedule.next_recovery_redraw(), Some(start + 60 * MINUTE));
}

#[test]
fn a_redraw_looked_at_ten_hours_late_is_due_and_the_next_one_counts_from_that_time() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_full_redraw(start);
    let late = start + 10 * HOUR;

    let due = schedule.next_recovery_redraw().unwrap();
    schedule.record_full_redraw(late);

    assert!(due <= late);
    assert_eq!(schedule.next_recovery_redraw(), Some(late + HOUR));
}

#[test]
fn every_full_redraw_moves_the_next_one_to_its_own_time_plus_the_interval() {
    let mut schedule = RedrawSchedule::new(Some(5 * MINUTE));
    let start = Instant::now();

    schedule.record_full_redraw(start);
    schedule.record_full_redraw(start + 2 * MINUTE);

    assert_eq!(
        schedule.next_recovery_redraw(),
        Some(start + 7 * MINUTE),
        "the old due time plus the interval would be a burst"
    );
}

#[test]
fn without_an_interval_no_redraw_is_ever_due() {
    let mut schedule = RedrawSchedule::new(None);

    assert_eq!(schedule.next_recovery_redraw(), None);
    schedule.record_full_redraw(Instant::now());
    assert_eq!(schedule.next_recovery_redraw(), None);
}

#[test]
fn before_the_first_full_redraw_no_redraw_is_due() {
    let schedule = build_default_schedule();

    assert_eq!(schedule.next_recovery_redraw(), None);
}

#[test]
fn while_dark_no_redraw_is_due_and_after_the_light_and_its_redraw_one_is_again() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_full_redraw(start);
    schedule.record_dark();

    assert_eq!(schedule.next_recovery_redraw(), None);

    let woken = start + 3 * HOUR;
    assert!(schedule.take_light(woken));
    schedule.record_full_redraw(woken);
    assert_eq!(schedule.next_recovery_redraw(), Some(woken + HOUR));
}

#[test]
fn a_new_schedule_is_lit_and_dark_lasts_until_the_light() {
    let mut schedule = build_default_schedule();
    let now = Instant::now();

    assert!(!schedule.is_dark());
    schedule.record_dark();
    assert!(schedule.is_dark());
    assert!(schedule.take_light(now));
    assert!(!schedule.is_dark());
}

#[test]
fn after_a_dark_the_light_is_taken_once_and_a_repeat_inside_the_merge_window_is_not() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();

    let answers = [
        schedule.take_light(start),
        schedule.take_light(start + RESUME_MERGE_WINDOW / 2),
        schedule.take_light(start + RESUME_MERGE_WINDOW - LITTLE),
        schedule.take_light(start + RESUME_MERGE_WINDOW),
    ];

    assert_eq!(answers, [true, false, false, true]);
}

#[test]
fn a_repeat_does_not_move_the_merge_window() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();
    assert!(schedule.take_light(start));

    assert!(!schedule.take_light(start + RESUME_MERGE_WINDOW - LITTLE));

    assert!(schedule.take_light(start + RESUME_MERGE_WINDOW));
    assert!(!schedule.take_light(start + RESUME_MERGE_WINDOW + LITTLE));
}

#[test]
fn a_dark_after_a_light_inside_the_merge_window_is_lit_again_by_the_next_light() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();
    assert!(schedule.take_light(start));

    schedule.record_dark();

    assert!(schedule.is_dark());
    assert!(
        schedule.take_light(start + SECOND),
        "the Screen would stay dark"
    );
    assert!(!schedule.is_dark());
}

#[test]
fn a_light_without_a_dark_before_is_taken_and_its_repeat_is_not() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();

    assert!(schedule.take_light(start));
    assert!(!schedule.take_light(start + SECOND));
    assert!(!schedule.is_dark());
}

#[test]
fn a_loss_is_not_withheld_at_first() {
    let schedule = build_default_schedule();
    let now = Instant::now();

    assert!(!schedule.is_loss_withheld(now));
    assert!(!schedule.is_loss_withheld(now + HOUR));
}

#[test]
fn a_loss_is_withheld_while_dark_however_long() {
    let mut schedule = build_default_schedule();
    let now = Instant::now();

    schedule.record_dark();

    assert!(schedule.is_loss_withheld(now));
    assert!(schedule.is_loss_withheld(now + 10 * HOUR));
}

#[test]
fn a_loss_is_withheld_until_the_grace_after_the_light_is_over() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();
    assert!(schedule.take_light(start));

    assert!(schedule.is_loss_withheld(start));
    assert!(schedule.is_loss_withheld(start + RESUME_STATUS_GRACE - LITTLE));
    assert!(!schedule.is_loss_withheld(start + RESUME_STATUS_GRACE));
    assert!(!schedule.is_loss_withheld(start + RESUME_STATUS_GRACE + SECOND));
}

#[test]
fn a_repeat_of_the_light_does_not_extend_the_grace() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();
    assert!(schedule.take_light(start));

    assert!(!schedule.take_light(start + RESUME_MERGE_WINDOW - SECOND));

    assert!(!schedule.is_loss_withheld(start + RESUME_STATUS_GRACE));
}

#[test]
fn a_new_light_after_a_new_dark_starts_a_new_grace() {
    let mut schedule = build_default_schedule();
    let start = Instant::now();
    schedule.record_dark();
    assert!(schedule.take_light(start));
    let later = start + 2 * HOUR;
    schedule.record_dark();
    assert!(schedule.take_light(later));

    assert!(schedule.is_loss_withheld(later + RESUME_STATUS_GRACE - LITTLE));
    assert!(!schedule.is_loss_withheld(later + RESUME_STATUS_GRACE));
}
