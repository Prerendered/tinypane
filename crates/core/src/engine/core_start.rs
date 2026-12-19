// Starts the Core step by step and shuts it down again.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

use crate::constants::engine::{ENGINE_QUEUE_CAPACITY, ENGINE_THREAD_NAME};
use crate::engine::engine_poster::EnginePoster;
use crate::engine::engine_task::{Engine, run_engine};
use crate::engine::power::subscribe_power_events;
use crate::engine::screen::start_screen;
use crate::engine::settings::{calculate_recovery_interval, load_settings};
use crate::engine::start_options::StartOptionsError;
use crate::features::screen::bring_up_test::BringUpTestError;
use crate::features::screen::screen_thread::{ScreenHandle, ScreenThread};
use crate::features::screen::simulated_screen::SimulatedScreen;
use crate::platform::data_folder::{DataFolder, DataFolderError, DataFolderLocator};
use crate::platform::instance_lock::{InstanceLock, InstanceLockError};
use crate::platform::power_events::PowerEventSubscription;
use crate::platform::tray_icon::TrayIcon;
use crate::platform::{CorePlatform, MessageLoop, MessageLoopStopper};
use crate::types::engine::{EngineHandle, EngineMessage};
use crate::types::start_options::StartOptions;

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
    #[error(
        "the Bring-up test needs the debug build, because this one cannot read the keyboard; run \"cargo build -p tinypane-core\" and then \"target\\debug\\tinypane-core.exe bring-up-test\""
    )]
    BringUpTestNeedsConsole,
    #[error("could not start the screen thread")]
    ScreenThreadStart { source: io::Error },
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
    // First, so it is dropped first: no late resume lights a Screen that is being given up.
    power_subscription: Option<Box<dyn PowerEventSubscription>>,
    engine: EngineHandle,
    engine_poster: EnginePoster,
    tray_icon: Arc<dyn TrayIcon>,
    engine_thread: JoinHandle<()>,
    stop_engine: oneshot::Sender<()>,
    message_loop: MessageLoop,
    screen_thread: ScreenThread,
    simulated_screen: Option<SimulatedScreen>,
    claimed: ClaimedDataFolder,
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
    let settings = load_settings(claimed.data_folder());
    let recovery_interval = calculate_recovery_interval(&settings);
    let message_loop = MessageLoop::new().map_err(|source| CoreError::MessageLoop { source })?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|source| CoreError::EngineStart { source })?;
    let (sender, receiver) = mpsc::channel(ENGINE_QUEUE_CAPACITY);
    let engine = EngineHandle::new(sender);
    let engine_poster = EnginePoster::new(engine.clone(), runtime.handle().clone());
    let tray_icon = Arc::clone(&platform.tray_icon);
    let engine_tray_icon = Arc::clone(&tray_icon);
    let (stop_engine, engine_stopped) = oneshot::channel();
    let guard = StopMessageLoopOnDrop(message_loop.stopper());
    let engine_thread = std::thread::Builder::new()
        .name(ENGINE_THREAD_NAME.to_owned())
        .spawn(move || {
            let _guard = guard;
            runtime.block_on(async {
                tokio::select! {
                    () = run_engine(Engine::new(settings, engine_tray_icon), receiver) => {}
                    _ = engine_stopped => {}
                }
            });
        })
        .map_err(|source| CoreError::EngineStart { source })?;
    let (screen_thread, simulated_screen) =
        match start_screen(options, engine_poster.clone(), recovery_interval) {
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
        power_subscription,
        engine,
        engine_poster,
        tray_icon,
        engine_thread,
        stop_engine,
        message_loop,
        screen_thread,
        simulated_screen,
        claimed,
    })
}

/// However the Engine thread ends, a panic included, the main thread must not keep waiting.
struct StopMessageLoopOnDrop(MessageLoopStopper);

impl Drop for StopMessageLoopOnDrop {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl RunningCore {
    pub fn engine(&self) -> &EngineHandle {
        &self.engine
    }

    pub fn screen(&self) -> &ScreenHandle {
        self.screen_thread.handle()
    }

    pub fn simulated_screen(&self) -> Option<&SimulatedScreen> {
        self.simulated_screen.as_ref()
    }

    pub fn stopper(&self) -> MessageLoopStopper {
        self.message_loop.stopper()
    }

    /// Blocks in the message loop until a stopper is used, then shuts down and takes the Tray
    /// icon away.
    pub fn run(self) -> Result<(), CoreError> {
        let engine_poster = self.engine_poster.clone();
        let on_action =
            move |action| engine_poster.post(EngineMessage::TrayActionChosen { action });
        if let Err(error) = self.tray_icon.add(Box::new(on_action)) {
            warn!(%error, "the tray icon cannot be added; the core runs on without it");
        }
        let loop_result = self
            .message_loop
            .run()
            .map_err(|source| CoreError::MessageLoop { source });
        let tray_icon = Arc::clone(&self.tray_icon);
        let shut_down_result = self.shut_down();
        tray_icon.remove();
        loop_result.and(shut_down_result)
    }

    /// Works while clones of the EngineHandle still exist: the thread is told to stop, not
    /// waited on to run dry. The lock is released last.
    pub fn shut_down(mut self) -> Result<(), CoreError> {
        drop(self.power_subscription.take());
        let _ = self.stop_engine.send(());
        let join_result = self.engine_thread.join();
        self.screen_thread.stop();
        drop(self.claimed);
        join_result.map_err(|_| CoreError::EngineStopped)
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
