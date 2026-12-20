// Starts the screen thread on the real or the Simulated screen.

use std::time::Duration;

use tracing::{info, warn};

use crate::constants::power::RECOVERY_REDRAW_UNIT;
use crate::constants::screen::{SCREEN_VARIABLE, SIMULATED_SCREEN_VALUE};
use crate::engine::core_start::CoreError;
use crate::engine::engine_poster::EnginePoster;
use crate::features::screen::screen_connector::{ScreenConnector, SerialConnector};
use crate::features::screen::screen_thread::{ScreenThread, spawn_screen_thread};
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::features::screen::start_frame::build_start_frame;
use crate::types::engine::EngineMessage;
use crate::types::layout::Orientation;
use crate::types::screen::Brightness;
use crate::types::start_options::StartOptions;

/// Opens nothing: the screen thread does, when it starts.
pub fn build_screen_connector(
    is_screen_simulated: bool,
) -> (Box<dyn ScreenConnector>, Option<SimulatedScreen>) {
    if is_screen_simulated {
        let screen = SimulatedScreen::new();
        (Box::new(screen.clone()), Some(screen))
    } else {
        (Box::new(SerialConnector), None)
    }
}

/// Never waits for the Screen: the start Frame is published and drawn when the thread is ready.
pub fn start_screen(
    options: &StartOptions,
    engine_poster: EnginePoster,
    recovery_interval: Option<Duration>,
) -> Result<(ScreenThread, Option<SimulatedScreen>), CoreError> {
    let (connector, simulated_screen) = build_screen_connector(options.is_screen_simulated);
    if let Some(value) = &options.ignored_screen_value {
        warn!(
            "{SCREEN_VARIABLE} is \"{value}\", not the accepted value \"{SIMULATED_SCREEN_VALUE}\"; the real Screen is used"
        );
    }
    info!(
        is_screen_simulated = options.is_screen_simulated,
        recovery_redraw = %describe_recovery_interval(recovery_interval),
        "the screen thread starts"
    );
    let screen_thread = spawn_screen_thread(
        connector,
        Brightness::DEFAULT,
        recovery_interval,
        move |status| {
            engine_poster.post(EngineMessage::ScreenStatusChanged { status });
        },
    )
    .map_err(|source| CoreError::ScreenThreadStart { source })?;
    screen_thread
        .handle()
        .publish_frame(build_start_frame(Orientation::Portrait));
    Ok((screen_thread, simulated_screen))
}

fn describe_recovery_interval(recovery_interval: Option<Duration>) -> String {
    recovery_interval.map_or_else(
        || "off".to_owned(),
        |interval| {
            format!(
                "every {} minutes",
                interval.as_secs() / RECOVERY_REDRAW_UNIT.as_secs()
            )
        },
    )
}
