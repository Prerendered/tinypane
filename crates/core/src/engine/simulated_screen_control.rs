// Runs the Core while a developer controls its Simulated screen.

use std::any::Any;
use std::sync::mpsc;
use std::thread;

use crate::constants::simulated_screen_control::SCREEN_CONTROL_THREAD_NAME;
use crate::engine::core_start::{CoreError, RunningCore};
use crate::engine::power::handle_power_event;
use crate::engine::quit::QuitRequester;
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::features::screen::simulated_screen_control::{
    ScreenControlError, format_simulated_screen_report, perform_screen_actions,
};
use crate::types::simulated_screen_control::ScheduledScreenAction;

/// Runs the Core. With the Simulated screen the counts go to `print_report` afterwards; with
/// actions one extra thread performs them beside the Core, which stays on the calling thread.
pub fn run_controlled_core(
    core: RunningCore,
    actions: &[ScheduledScreenAction],
    print_report: impl FnOnce(&str),
) -> Result<(), CoreError> {
    let Some(simulated_screen) = core.simulated_screen().cloned() else {
        return core.run();
    };
    let outcome = if actions.is_empty() {
        core.run()
    } else {
        match run_with_control_thread(core, actions, &simulated_screen) {
            Ok(outcome) => outcome,
            Err(panic) => {
                print_report(&format_simulated_screen_report(&simulated_screen));
                std::panic::resume_unwind(panic)
            }
        }
    };
    print_report(&format_simulated_screen_report(&simulated_screen));
    outcome
}

fn run_with_control_thread(
    core: RunningCore,
    actions: &[ScheduledScreenAction],
    simulated_screen: &SimulatedScreen,
) -> Result<Result<(), CoreError>, Box<dyn Any + Send>> {
    let screen = core.screen().clone();
    let control_quit_requester = core.quit_requester().clone();
    let quit_requester = core.quit_requester().clone();
    let (core_ended_sender, core_ended) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let control = thread::Builder::new()
            .name(SCREEN_CONTROL_THREAD_NAME.to_owned())
            .spawn_scoped(scope, move || {
                let _ends_core_on_panic = EndCoreOnPanic(&control_quit_requester);
                let result = perform_screen_actions(
                    actions,
                    simulated_screen,
                    &screen,
                    |event| handle_power_event(&screen, event),
                    || control_quit_requester.end_message_loop(),
                    &core_ended,
                );
                if result.is_err() {
                    control_quit_requester.end_message_loop();
                }
                result
            });
        let control = match control {
            Ok(control) => control,
            Err(source) => {
                quit_requester.end_message_loop();
                let run_result = core.run();
                return Ok(run_result.and(Err(ScreenControlError::ThreadStart { source }.into())));
            }
        };
        let run_result = core.run();
        drop(core_ended_sender);
        let control_result = match control.join() {
            Ok(result) => result,
            Err(panic) => return Err(panic),
        };
        Ok(run_result.and(control_result.map_err(CoreError::from)))
    })
}

/// A panic in the control thread must not leave the Core running without its control.
struct EndCoreOnPanic<'a>(&'a QuitRequester);

impl Drop for EndCoreOnPanic<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.end_message_loop();
        }
    }
}
