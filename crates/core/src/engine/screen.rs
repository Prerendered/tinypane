// Starts the screen thread on the real or the Simulated screen.

use tracing::info;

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
) -> Result<(ScreenThread, Option<SimulatedScreen>), CoreError> {
    let (connector, simulated_screen) = build_screen_connector(options.is_screen_simulated);
    info!(
        is_screen_simulated = options.is_screen_simulated,
        "the screen thread starts"
    );
    let screen_thread = spawn_screen_thread(connector, Brightness::DEFAULT, move |status| {
        engine_poster.post(EngineMessage::ScreenStatusChanged { status });
    })
    .map_err(|source| CoreError::ScreenThreadStart { source })?;
    screen_thread
        .handle()
        .publish_frame(build_start_frame(Orientation::Portrait));
    Ok((screen_thread, simulated_screen))
}
