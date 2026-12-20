// Performs the actions a developer asked the Simulated screen for.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::constants::simulated_screen_control::{
    PICTURE_ACTION, PICTURE_FILE_EXTENSION, PICTURE_WAIT_LIMIT, PORT_BUSY_ACTION, PORT_FREE_ACTION,
    REPLUG_ACTION, RESUME_ACTION, SLEEP_ACTION, STOP_ACTION, UNPLUG_ACTION,
};
use crate::features::screen::picture_png::encode_picture_png;
use crate::features::screen::screen_thread::ScreenHandle;
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::types::power::PowerEvent;
use crate::types::simulated_screen_control::{ScheduledScreenAction, SimulatedScreenAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ScreenActionError {
    #[error("--at needs a number of seconds and then an action, for example: --at 2 unplug")]
    Incomplete,
    #[error(
        "--at knows these actions: picture <file.png>, unplug, replug <port name>, port-busy (the Core sees it at its next connect, so add a replug), port-free, sleep, resume, stop"
    )]
    UnknownAction,
    #[error("picture needs a file name that ends in .png")]
    BadPicturePath,
    #[error("replug needs a port name of letters and digits, for example SIM2")]
    BadPortName,
    #[error(
        "--at controls the Simulated screen only and the real Screen is in use; set TINYPANE_SCREEN=simulated or start with scripts/dev.sh"
    )]
    RealScreen,
}

#[derive(Debug, thiserror::Error)]
pub enum ScreenControlError {
    #[error("could not save the picture to {}", path.display())]
    SavePicture {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not start the control of the simulated screen")]
    ThreadStart { source: std::io::Error },
}

/// Called after `--at` was taken: reads the seconds, the action and its value, nothing more.
pub fn parse_screen_action(
    arguments: &mut impl Iterator<Item = OsString>,
) -> Result<ScheduledScreenAction, ScreenActionError> {
    let due_after = arguments
        .next()
        .and_then(|text| text.to_str()?.parse::<f64>().ok())
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .ok_or(ScreenActionError::Incomplete)?;
    let word = arguments.next().ok_or(ScreenActionError::Incomplete)?;
    let action = match word.to_str().ok_or(ScreenActionError::UnknownAction)? {
        PICTURE_ACTION => SimulatedScreenAction::SavePicture {
            path: parse_picture_path(arguments.next())?,
        },
        UNPLUG_ACTION => SimulatedScreenAction::Unplug,
        REPLUG_ACTION => SimulatedScreenAction::Replug {
            port_name: parse_port_name(arguments.next())?,
        },
        PORT_BUSY_ACTION => SimulatedScreenAction::OccupyPort,
        PORT_FREE_ACTION => SimulatedScreenAction::FreePort,
        SLEEP_ACTION => SimulatedScreenAction::Sleep,
        RESUME_ACTION => SimulatedScreenAction::Resume,
        STOP_ACTION => SimulatedScreenAction::StopCore,
        _ => return Err(ScreenActionError::UnknownAction),
    };
    Ok(ScheduledScreenAction { due_after, action })
}

/// A mistyped command must not replace a file of another kind.
fn parse_picture_path(value: Option<OsString>) -> Result<PathBuf, ScreenActionError> {
    let path = PathBuf::from(value.ok_or(ScreenActionError::BadPicturePath)?);
    let is_png = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(PICTURE_FILE_EXTENSION));
    if is_png {
        Ok(path)
    } else {
        Err(ScreenActionError::BadPicturePath)
    }
}

/// Letters and digits only, so a forgotten name does not swallow the next `--at`.
fn parse_port_name(value: Option<OsString>) -> Result<String, ScreenActionError> {
    value
        .and_then(|name| name.into_string().ok())
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()))
        .ok_or(ScreenActionError::BadPortName)
}

/// Blocks until the last action is done, `StopCore` ran, an action failed or the Core ended
/// (`core_ended` disconnected or sent).
///
/// The closures stand in for the engine, which a feature must not import. Sleep tells the Core
/// first: the other way round the port dies before it can send the darkening command.
pub fn perform_screen_actions(
    actions: &[ScheduledScreenAction],
    simulated_screen: &SimulatedScreen,
    screen: &ScreenHandle,
    send_power_event: impl Fn(PowerEvent),
    stop_core: impl Fn(),
    core_ended: &Receiver<()>,
) -> Result<(), ScreenControlError> {
    let mut sorted: Vec<&ScheduledScreenAction> = actions.iter().collect();
    sorted.sort_by_key(|scheduled| scheduled.due_after);
    let mut dropped_action_count = sorted.len();
    let result = perform_sorted_actions(
        &sorted,
        &mut dropped_action_count,
        simulated_screen,
        screen,
        send_power_event,
        stop_core,
        core_ended,
    );
    if dropped_action_count > 0 {
        info!(
            dropped_action_count,
            "simulated screen actions were not performed"
        );
    }
    result
}

/// `remaining` counts the actions neither done nor failed, kept current for the caller.
fn perform_sorted_actions(
    sorted: &[&ScheduledScreenAction],
    remaining: &mut usize,
    simulated_screen: &SimulatedScreen,
    screen: &ScreenHandle,
    send_power_event: impl Fn(PowerEvent),
    stop_core: impl Fn(),
    core_ended: &Receiver<()>,
) -> Result<(), ScreenControlError> {
    let started_at = Instant::now();
    for scheduled in sorted {
        // Comparing durations, never adding one to an Instant: a huge value would panic.
        let wait = scheduled.due_after.saturating_sub(started_at.elapsed());
        if !matches!(
            core_ended.recv_timeout(wait),
            Err(RecvTimeoutError::Timeout)
        ) {
            return Ok(());
        }
        *remaining -= 1;
        match &scheduled.action {
            SimulatedScreenAction::SavePicture { path } => {
                save_picture(path, simulated_screen, screen)?;
            }
            SimulatedScreenAction::Unplug => simulated_screen.unplug(),
            SimulatedScreenAction::Replug { port_name } => simulated_screen.replug(port_name),
            SimulatedScreenAction::OccupyPort => simulated_screen.set_port_busy(true),
            SimulatedScreenAction::FreePort => simulated_screen.set_port_busy(false),
            SimulatedScreenAction::Sleep => {
                send_power_event(PowerEvent::Suspending);
                simulated_screen.sleep();
            }
            SimulatedScreenAction::Resume => {
                simulated_screen.resume();
                send_power_event(PowerEvent::Resumed);
            }
            SimulatedScreenAction::StopCore => {
                log_performed_action(&scheduled.action, simulated_screen);
                stop_core();
                return Ok(());
            }
        }
        log_performed_action(&scheduled.action, simulated_screen);
    }
    Ok(())
}

fn save_picture(
    path: &Path,
    simulated_screen: &SimulatedScreen,
    screen: &ScreenHandle,
) -> Result<(), ScreenControlError> {
    if !screen.wait_until_idle(PICTURE_WAIT_LIMIT) {
        warn!("the screen is still being drawn; the saved picture may be incomplete");
    }
    let to_error = |source: std::io::Error| ScreenControlError::SavePicture {
        path: path.to_path_buf(),
        source,
    };
    let file_bytes =
        encode_picture_png(&simulated_screen.picture()).map_err(|e| to_error(e.into()))?;
    std::fs::write(path, file_bytes).map_err(to_error)
}

fn log_performed_action(action: &SimulatedScreenAction, simulated_screen: &SimulatedScreen) {
    info!(
        ?action,
        is_backlight_on = simulated_screen.is_backlight_on(),
        is_port_open = simulated_screen.is_port_open(),
        pixel_bytes_received = simulated_screen.pixel_bytes_received(),
        protocol_violations = simulated_screen.protocol_violations(),
        "performed a simulated screen action"
    );
}

/// The counts a developer checks after a run.
pub fn format_simulated_screen_report(simulated_screen: &SimulatedScreen) -> String {
    let mut report = format!(
        "simulated screen: {} pixel bytes received, {} protocol violation{}",
        simulated_screen.pixel_bytes_received(),
        simulated_screen.protocol_violations(),
        if simulated_screen.protocol_violations() == 1 {
            ""
        } else {
            "s"
        }
    );
    if let Some(violation) = simulated_screen.last_protocol_violation() {
        report.push_str(&format!(" (last: {violation})"));
    }
    report
}
