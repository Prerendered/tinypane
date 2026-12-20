// Starts the Bring-up test on the real or the Simulated screen.

use crate::constants::bring_up_test::{PIPED_INPUT_NOTICE, SIMULATED_NOTICE};
use crate::constants::screen::SIMULATED_PORT_NAME;
use crate::engine::core_start::CoreError;
use crate::features::screen::bring_up_conversation::BringUpConversation;
use crate::features::screen::bring_up_test::{
    BringUpTestError, ConnectedScreen, run_bring_up_test,
};
use crate::features::screen::serial_transport::{SerialTransport, SystemSerialPorts};
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::types::start_options::StartOptions;

/// Opens a real port only when `options.is_screen_simulated` is false.
pub fn start_bring_up_test(
    options: &StartOptions,
    is_keyboard_input: bool,
    conversation: &mut dyn BringUpConversation,
) -> Result<(), CoreError> {
    if !is_keyboard_input {
        conversation
            .tell(PIPED_INPUT_NOTICE)
            .map_err(|source| BringUpTestError::Conversation { source })?;
    }
    if options.is_screen_simulated {
        conversation
            .tell(SIMULATED_NOTICE)
            .map_err(|source| BringUpTestError::Conversation { source })?;
        let screen = SimulatedScreen::new();
        // The real link is slow, so the timings and the waits look like it.
        screen.set_link_throttled(true);
        let mut connect_screen = || {
            let transport = screen.connect()?;
            Ok(ConnectedScreen {
                port_name: SIMULATED_PORT_NAME.to_owned(),
                transport: Box::new(transport),
            })
        };
        run_bring_up_test(&mut connect_screen, conversation)?;
        conversation
            .tell(&format!(
                "Protocol violations: {}",
                screen.protocol_violations()
            ))
            .map_err(|source| BringUpTestError::Conversation { source })?;
    } else {
        let mut connect_screen = || {
            let transport = SerialTransport::connect(&SystemSerialPorts)?;
            Ok(ConnectedScreen {
                port_name: transport.port_name().to_owned(),
                transport: Box::new(transport),
            })
        };
        run_bring_up_test(&mut connect_screen, conversation)?;
    }
    Ok(())
}
