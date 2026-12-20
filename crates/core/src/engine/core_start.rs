// Starts the Core step by step and shuts it down again.

use std::fmt;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

use crate::constants::engine::{ENGINE_QUEUE_CAPACITY, ENGINE_THREAD_NAME};
use crate::constants::quit::{QUIT_DEADLINE, QUIT_RESERVE};
use crate::constants::screen::SCREEN_STOP_LIMIT;
use crate::engine::engine_poster::EnginePoster;
use crate::engine::engine_task::{Engine, run_engine};
use crate::engine::power::subscribe_power_events;
use crate::engine::quit::{CoreParts, QuitRequester};
use crate::engine::screen::start_screen;
use crate::engine::settings::{calculate_recovery_interval, load_settings};
use crate::engine::start_options::StartOptionsError;
use crate::features::screen::bring_up_test::BringUpTestError;
use crate::features::screen::screen_thread::ScreenHandle;
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::features::screen::simulated_screen_control::ScreenControlError;
use crate::platform::data_folder::{DataFolder, DataFolderError, DataFolderLocator};
use crate::platform::instance_lock::{InstanceLock, InstanceLockError};
use crate::platform::tray_icon::TrayIcon;
use crate::platform::{CorePlatform, MessageLoop, MessageLoopStopper};
use crate::types::engine::EngineHandle;
use crate::types::quit::QuitReason;
use crate::types::start_options::StartOptions;
use crate::types::tray::TrayAction;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    StartOptions(#[from] StartOptionsError),
    #[error(
        "TinyPane does not run with administrator rights; start it without \"Run as administrator\""
    )]
    RunsAsAdmin,
    #[error("could not check that TinyPane runs without administrator rights")]
    RightsUnknown { source: io::Error },
    #[error(transparent)]
    DataFolder(#[from] DataFolderError),
    #[error(transparent)]
    InstanceLock(InstanceLockError),
    #[error("TinyPane is already running with the data folder {}", data_folder_path.display())]
    AlreadyRunning { data_folder_path: PathBuf },
    #[error("could not start the engine")]
    EngineStart { source: io::Error },
    #[error("the Windows message loop failed")]
    MessageLoop { source: io::Error },
    #[error(transparent)]
    BringUpTest(#[from] BringUpTestError),
    #[error(transparent)]
    ScreenControl(#[from] ScreenControlError),
    #[error(
        "the Bring-up test needs the debug build, because this one cannot read the keyboard; run \"cargo build -p tinypane-core\" and then \"target\\debug\\tinypane-core.exe bring-up-test\""
    )]
    BringUpTestNeedsConsole,
    #[error("could not start the screen thread")]
    ScreenThreadStart { source: io::Error },
    #[error("the screen did not stop in time")]
    ScreenStopTimedOut,
    #[error("the engine stopped unexpectedly")]
    EngineStopped,
}

/// A Data folder this Core has the Instance lock on.
#[derive(Debug)]
pub struct ClaimedDataFolder {
    data_folder: DataFolder,
    _instance_lock: InstanceLock,
}

impl ClaimedDataFolder {
    pub fn data_folder(&self) -> &DataFolder {
        &self.data_folder
    }
}

/// The locator is asked only when the options name no folder.
pub fn claim_data_folder(
    options: &StartOptions,
    locator: &dyn DataFolderLocator,
) -> Result<ClaimedDataFolder, CoreError> {
    let path = match &options.data_folder_path {
        Some(path) => path.clone(),
        None => locator.get_default_path()?,
    };
    let data_folder = DataFolder::open(&path)?;
    let instance_lock = InstanceLock::acquire(&data_folder).map_err(|error| match error {
        InstanceLockError::Held => CoreError::AlreadyRunning {
            data_folder_path: data_folder.path().to_path_buf(),
        },
        other => CoreError::InstanceLock(other),
    })?;
    Ok(ClaimedDataFolder {
        data_folder,
        _instance_lock: instance_lock,
    })
}

/// A started Core: the Engine thread runs, and the thread that calls `run` becomes the
/// message loop's.
pub struct RunningCore {
    parts: CoreParts,
    engine: EngineHandle,
    tray_icon: Arc<dyn TrayIcon>,
    message_loop: MessageLoop,
    simulated_screen: Option<SimulatedScreen>,
    quit_requester: QuitRequester,
}

impl fmt::Debug for RunningCore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RunningCore")
            .finish_non_exhaustive()
    }
}

/// Call it on the thread that will call `run`.
pub fn start_core(
    claimed: ClaimedDataFolder,
    options: &StartOptions,
    platform: &CorePlatform,
) -> Result<RunningCore, CoreError> {
    start_core_with_quit_deadline(claimed, options, platform, QUIT_DEADLINE)
}

/// `start_core` with another time limit for a Quit. Tests give a longer one, so a slow machine
/// cannot end them.
pub fn start_core_with_quit_deadline(
    claimed: ClaimedDataFolder,
    options: &StartOptions,
    platform: &CorePlatform,
    quit_deadline: Duration,
) -> Result<RunningCore, CoreError> {
    let settings = load_settings(claimed.data_folder());
    let recovery_interval = calculate_recovery_interval(&settings);
    let message_loop = MessageLoop::new().map_err(|source| CoreError::MessageLoop { source })?;
    let tray_icon = Arc::clone(&platform.tray_icon);
    let quit_requester = QuitRequester::new(
        message_loop.stopper(),
        Arc::clone(&tray_icon),
        Arc::clone(&platform.process_exit),
        quit_deadline,
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|source| CoreError::EngineStart { source })?;
    let (sender, receiver) = mpsc::channel(ENGINE_QUEUE_CAPACITY);
    let engine = EngineHandle::new(sender);
    let engine_poster = EnginePoster::new(engine.clone(), runtime.handle().clone());
    let engine_tray_icon = Arc::clone(&tray_icon);
    let (stop_engine, engine_stopped) = oneshot::channel();
    let engine_quit_requester = quit_requester.clone();
    let engine_thread = std::thread::Builder::new()
        .name(ENGINE_THREAD_NAME.to_owned())
        .spawn(move || {
            run_engine_thread(
                runtime,
                run_engine(Engine::new(settings, engine_tray_icon), receiver),
                engine_stopped,
                engine_quit_requester,
            );
        })
        .map_err(|source| CoreError::EngineStart { source })?;
    let (screen_thread, simulated_screen) =
        match start_screen(options, engine_poster, recovery_interval) {
            Ok(started) => started,
            Err(error) => {
                let _ = stop_engine.send(());
                let _ = engine_thread.join();
                return Err(error);
            }
        };
    let power_subscription =
        subscribe_power_events(platform.power_events.as_ref(), screen_thread.handle());
    info!("the core is running");
    Ok(RunningCore {
        parts: CoreParts::new(
            power_subscription,
            stop_engine,
            engine_thread,
            screen_thread,
            claimed,
        ),
        engine,
        tray_icon,
        message_loop,
        simulated_screen,
        quit_requester,
    })
}

/// What the Engine thread runs: `work` until it ends or `engine_stopped` resolves (a sent stop,
/// or its sender dropped). A planned end, the stop, only ends the message loop. Any other end,
/// `work` completing or a panic, also starts the Quit limit first, so a menu that is open cannot
/// keep the process waiting.
pub fn run_engine_thread(
    runtime: tokio::runtime::Runtime,
    work: impl Future<Output = ()>,
    engine_stopped: oneshot::Receiver<()>,
    quit_requester: QuitRequester,
) {
    let mut guard = EndMessageLoopOnDrop {
        quit_requester,
        is_planned: false,
    };
    guard.is_planned = runtime.block_on(async {
        // Biased: the stop is checked first, so a planned stop that arrives together with the
        // end of the work is never counted as an unplanned end.
        tokio::select! {
            biased;
            _ = engine_stopped => true,
            () = work => false,
        }
    });
}

/// However the Engine thread ends, a panic included, the main thread must not keep waiting, and
/// a menu that is open must not hold it. An end that was not planned starts the Quit limit too.
struct EndMessageLoopOnDrop {
    quit_requester: QuitRequester,
    is_planned: bool,
}

impl Drop for EndMessageLoopOnDrop {
    fn drop(&mut self) {
        if !self.is_planned && self.quit_requester.start_deadline() {
            warn!("the engine thread ended by itself; the core quits");
        }
        self.quit_requester.end_message_loop();
    }
}

/// What a Quit gave, in a form that can be given more than once.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShutDownOutcome {
    Done,
    ScreenStopTimedOut,
    EngineStopped,
}

impl ShutDownOutcome {
    fn into_result(self) -> Result<(), CoreError> {
        match self {
            ShutDownOutcome::Done => Ok(()),
            ShutDownOutcome::ScreenStopTimedOut => Err(CoreError::ScreenStopTimedOut),
            ShutDownOutcome::EngineStopped => Err(CoreError::EngineStopped),
        }
    }
}

/// What the callbacks of the Tray icon and `run` share: the parts to end, and what ending them
/// gave.
struct QuitState {
    parts: Option<CoreParts>,
    outcome: Option<ShutDownOutcome>,
}

/// Runs the sequence once, holding the lock while it runs: a second caller on another thread
/// waits for the end. On the main thread there is never a second one inside, because the sequence
/// handles no messages.
fn shut_down_once(state: &Mutex<QuitState>, quit_requester: &QuitRequester) -> ShutDownOutcome {
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(parts) = state.parts.take() {
        let screen_limit = quit_requester.time_left().saturating_sub(QUIT_RESERVE);
        state.outcome = Some(match parts.shut_down(screen_limit) {
            Ok(()) => ShutDownOutcome::Done,
            Err(CoreError::ScreenStopTimedOut) => ShutDownOutcome::ScreenStopTimedOut,
            Err(_) => ShutDownOutcome::EngineStopped,
        });
    }
    // No outcome without parts can only mean that the sequence panicked.
    state.outcome.unwrap_or(ShutDownOutcome::EngineStopped)
}

fn quit(state: &Mutex<QuitState>, quit_requester: &QuitRequester, reason: QuitReason) {
    quit_requester.request(reason);
    shut_down_once(state, quit_requester);
}

impl RunningCore {
    pub fn engine(&self) -> &EngineHandle {
        &self.engine
    }

    pub fn screen(&self) -> &ScreenHandle {
        self.parts.screen()
    }

    pub fn simulated_screen(&self) -> Option<&SimulatedScreen> {
        self.simulated_screen.as_ref()
    }

    pub fn stopper(&self) -> MessageLoopStopper {
        self.message_loop.stopper()
    }

    pub fn quit_requester(&self) -> &QuitRequester {
        &self.quit_requester
    }

    /// Blocks in the message loop until a Quit or a stopper ends it, then shuts down within the
    /// Quit's time limit and takes the Tray icon away last. A Quit from the menu or from Windows
    /// runs the whole sequence from inside the message loop.
    pub fn run(self) -> Result<(), CoreError> {
        let quit_requester = self.quit_requester.clone();
        let state = Arc::new(Mutex::new(QuitState {
            parts: Some(self.parts),
            outcome: None,
        }));
        let action_state = Arc::clone(&state);
        let action_requester = quit_requester.clone();
        let on_action = move |action| match action {
            TrayAction::Quit => quit(&action_state, &action_requester, QuitReason::TrayIcon),
        };
        let request_state = Arc::clone(&state);
        let request_requester = quit_requester.clone();
        let on_quit_request = move |reason| quit(&request_state, &request_requester, reason);
        if let Err(error) = self
            .tray_icon
            .add(Box::new(on_action), Box::new(on_quit_request))
        {
            warn!(%error, "the tray icon cannot be added; the core runs on without it");
        }
        let loop_result = self
            .message_loop
            .run()
            .map_err(|source| CoreError::MessageLoop { source });
        if quit_requester.start_deadline() {
            info!("the message loop ended; the core quits");
        }
        let outcome = shut_down_once(&state, &quit_requester);
        self.tray_icon.remove();
        if outcome == ShutDownOutcome::ScreenStopTimedOut {
            quit_requester.end_process();
        } else {
            quit_requester.finish();
            info!("the core has quit");
        }
        loop_result.and(outcome.into_result())
    }

    /// Works while clones of the EngineHandle still exist: the thread is told to stop, not
    /// waited on to run dry. It leaves the Screen Dark and releases the lock last; no Tray icon
    /// and no time limit.
    pub fn shut_down(self) -> Result<(), CoreError> {
        self.parts.shut_down(SCREEN_STOP_LIMIT)
    }
}

/// The error and its sources on one line, so a terminal and a log both show it whole.
pub fn format_exit_reason(error: &dyn std::error::Error) -> String {
    let mut reason = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        reason.push_str(": ");
        reason.push_str(&cause.to_string());
        source = cause.source();
    }
    reason.replace(['\r', '\n'], " ").trim().to_owned()
}
