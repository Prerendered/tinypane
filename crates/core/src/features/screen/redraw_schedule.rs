// Decides when the Screen goes Dark, is lit again and is fully redrawn.

use std::time::{Duration, Instant};

use crate::constants::power::{RESUME_MERGE_WINDOW, RESUME_STATUS_GRACE};

/// Pure: the time is always passed in. Lit at first.
#[derive(Debug)]
pub struct RedrawSchedule {
    recovery_interval: Option<Duration>,
    is_dark: bool,
    last_light_at: Option<Instant>,
    next_recovery_redraw_at: Option<Instant>,
}

impl RedrawSchedule {
    /// `None` turns the Recovery redraw off.
    pub fn new(recovery_interval: Option<Duration>) -> RedrawSchedule {
        RedrawSchedule {
            recovery_interval,
            is_dark: false,
            last_light_at: None,
            next_recovery_redraw_at: None,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.is_dark
    }

    pub fn record_dark(&mut self) {
        self.is_dark = true;
    }

    /// True: light the Screen, which is no longer dark. False only for a repeat: not dark and
    /// less than `RESUME_MERGE_WINDOW` since the last true.
    pub fn take_light(&mut self, now: Instant) -> bool {
        let is_repeat = !self.is_dark
            && self
                .last_light_at
                .is_some_and(|at| now.saturating_duration_since(at) < RESUME_MERGE_WINDOW);
        if is_repeat {
            return false;
        }
        self.is_dark = false;
        self.last_light_at = Some(now);
        self.next_recovery_redraw_at = None;
        true
    }

    /// The next Recovery redraw is due one interval after `now`, never after the old time: that
    /// rules out a burst after a long wait.
    pub fn record_full_redraw(&mut self, now: Instant) {
        self.next_recovery_redraw_at = self.recovery_interval.map(|interval| now + interval);
    }

    /// `None` when off, when dark, and before the first Full redraw.
    pub fn next_recovery_redraw(&self) -> Option<Instant> {
        if self.is_dark {
            return None;
        }
        self.next_recovery_redraw_at
    }

    /// A lost Screen is not reported while dark, nor for `RESUME_STATUS_GRACE` after a light.
    pub fn is_loss_withheld(&self, now: Instant) -> bool {
        self.is_dark
            || self
                .last_light_at
                .is_some_and(|at| now.saturating_duration_since(at) < RESUME_STATUS_GRACE)
    }
}
