// Decides when to look for the Screen again, with growing delays.

use std::time::{Duration, Instant};

use crate::constants::screen::{SCREEN_SEARCH_FIRST_DELAY, SCREEN_SEARCH_MAX_DELAY};

/// Pure: the time is always passed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenSearch {
    next_attempt_at: Instant,
    next_delay: Duration,
}

impl ScreenSearch {
    /// Due at once.
    pub fn new(now: Instant) -> ScreenSearch {
        ScreenSearch {
            next_attempt_at: now,
            next_delay: SCREEN_SEARCH_FIRST_DELAY,
        }
    }

    pub fn next_attempt_at(&self) -> Instant {
        self.next_attempt_at
    }

    pub fn is_due(&self, now: Instant) -> bool {
        now >= self.next_attempt_at
    }

    /// Due again after the current delay, which then doubles up to `SCREEN_SEARCH_MAX_DELAY`.
    pub fn record_failure(&mut self, now: Instant) {
        self.next_attempt_at = now + self.next_delay;
        self.next_delay = (self.next_delay * 2).min(SCREEN_SEARCH_MAX_DELAY);
    }

    /// The same as `new`.
    pub fn restart(&mut self, now: Instant) {
        *self = ScreenSearch::new(now);
    }
}
