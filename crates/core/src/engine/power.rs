// Passes sleep and wake-up on to the screen thread.

use std::sync::Arc;

use tracing::{info, warn};

use crate::constants::power::SLEEP_WAIT_LIMIT;
use crate::constants::screen::DARK_SCREEN_METHOD;
use crate::features::screen::screen_thread::ScreenHandle;
use crate::platform::power_events::{PowerEventSubscription, PowerEvents};
use crate::types::power::PowerEvent;

/// A failure costs one log line: the Core runs on, and the Recovery redraw still works.
pub fn subscribe_power_events(
    power_events: &dyn PowerEvents,
    screen: &ScreenHandle,
) -> Option<Box<dyn PowerEventSubscription>> {
    let screen = screen.clone();
    let handler = Arc::new(move |event| handle_power_event(&screen, event));
    match power_events.subscribe(handler) {
        Ok(subscription) => Some(subscription),
        Err(error) => {
            warn!(%error, "could not listen for the PC sleeping and waking; the screen stays as it is");
            None
        }
    }
}

/// Runs on a thread of the OS. Before sleep it holds the PC up for at most `SLEEP_WAIT_LIMIT`.
pub fn handle_power_event(screen: &ScreenHandle, event: PowerEvent) {
    match event {
        PowerEvent::Suspending => {
            screen.darken_screen(DARK_SCREEN_METHOD);
            if screen.wait_until_idle(SLEEP_WAIT_LIMIT) {
                info!("the PC goes to sleep; the screen is dark");
            } else {
                warn!("the PC goes to sleep before the screen could be made dark");
            }
        }
        PowerEvent::Resumed => {
            screen.light_screen();
            info!("the PC woke up; the light of the screen was requested");
        }
    }
}
