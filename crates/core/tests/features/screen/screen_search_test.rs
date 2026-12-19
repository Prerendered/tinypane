// Covers the delays between two searches for the Screen.

use std::time::{Duration, Instant};

use tinypane_core::constants::screen::{SCREEN_SEARCH_FIRST_DELAY, SCREEN_SEARCH_MAX_DELAY};
use tinypane_core::features::screen::screen_search::ScreenSearch;

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_new_search_is_due_at_once() {
    let now = Instant::now();

    let search = ScreenSearch::new(now);

    assert_eq!(search.next_attempt_at(), now);
    assert!(search.is_due(now));
    assert!(search.is_due(now + SECOND));
}

#[test]
fn six_failures_wait_2_4_8_16_25_and_25_seconds() {
    let now = Instant::now();
    let mut search = ScreenSearch::new(now);

    let waits: Vec<Duration> = (0..6)
        .map(|_| {
            search.record_failure(now);
            search.next_attempt_at() - now
        })
        .collect();

    assert_eq!(
        waits,
        [2, 4, 8, 16, 25, 25].map(Duration::from_secs),
        "the first delay is {SCREEN_SEARCH_FIRST_DELAY:?}"
    );
}

#[test]
fn a_thousand_more_failures_stay_at_the_longest_delay_and_that_is_at_most_30_seconds() {
    let now = Instant::now();
    let mut search = ScreenSearch::new(now);
    for _ in 0..6 {
        search.record_failure(now);
    }

    for _ in 0..1_000 {
        search.record_failure(now);

        assert_eq!(search.next_attempt_at() - now, SCREEN_SEARCH_MAX_DELAY);
    }
    assert!(SCREEN_SEARCH_MAX_DELAY <= Duration::from_secs(30));
}

#[test]
fn the_delay_counts_from_the_time_the_failure_is_recorded() {
    let start = Instant::now();
    let mut search = ScreenSearch::new(start);
    let later = start + Duration::from_secs(100);

    search.record_failure(later);

    assert_eq!(search.next_attempt_at(), later + SCREEN_SEARCH_FIRST_DELAY);
    assert!(!search.is_due(later));
}

#[test]
fn it_is_not_due_one_millisecond_early_and_due_exactly_on_time() {
    let now = Instant::now();
    let mut search = ScreenSearch::new(now);
    search.record_failure(now);
    let due_at = search.next_attempt_at();

    assert!(!search.is_due(due_at - Duration::from_millis(1)));
    assert!(search.is_due(due_at));
    assert!(search.is_due(due_at + Duration::from_millis(1)));
}

#[test]
fn restart_after_many_failures_is_due_at_once_and_the_next_delay_is_2_seconds_again() {
    let now = Instant::now();
    let mut search = ScreenSearch::new(now);
    for _ in 0..20 {
        search.record_failure(now);
    }
    let restarted_at = now + Duration::from_secs(60);

    search.restart(restarted_at);

    assert_eq!(search.next_attempt_at(), restarted_at);
    assert!(search.is_due(restarted_at));
    search.record_failure(restarted_at);
    assert_eq!(
        search.next_attempt_at(),
        restarted_at + SCREEN_SEARCH_FIRST_DELAY
    );
}

#[test]
fn restart_is_the_same_as_a_new_search() {
    let now = Instant::now();
    let mut search = ScreenSearch::new(now);
    for _ in 0..4 {
        search.record_failure(now);
    }

    search.restart(now);

    assert_eq!(search, ScreenSearch::new(now));
}
