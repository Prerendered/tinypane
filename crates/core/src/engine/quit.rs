// Ends the Core in one fixed order, within a time limit.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;
use tracing::{info, warn};

use crate::constants::quit::QUIT_DEADLINE_THREAD_NAME;
use crate::constants::screen::DARK_SCREEN_METHOD;
use crate::engine::core_start::{ClaimedDataFolder, CoreError};
use crate::features::screen::screen_thread::{ScreenHandle, ScreenThread};
use crate::platform::MessageLoopStopper;
use crate::platform::power_events::PowerEventSubscription;
use crate::platform::process_exit::ProcessExit;
use crate::platform::tray_icon::TrayIcon;
use crate::types::quit::QuitReason;

/// Where the time limit of a Quit stands.
enum Limit {
    NotStarted,
    /// The thread is `None` when it could not be created.
    Running {
        finish: Option<mpsc::Sender<()>>,
        thread: Option<JoinHandle<()>>,
    },
    /// The Core ended in time, or the process was ended: nothing is left to do.
    Over,
}

struct QuitState {
    limit: Limit,
    started_at: Option<Instant>,
}

struct QuitShared {
    stopper: MessageLoopStopper,
    tray_icon: Arc<dyn TrayIcon>,
    process_exit: Arc<dyn ProcessExit>,
    deadline: Duration,
    state: Mutex<QuitState>,
}

/// Asks the Core to Quit and keeps its time limit. Clones share one limit.
#[derive(Clone)]
pub struct QuitRequester {
    shared: Arc<QuitShared>,
}

impl QuitRequester {
    /// Starts nothing.
    pub fn new(
        stopper: MessageLoopStopper,
        tray_icon: Arc<dyn TrayIcon>,
        process_exit: Arc<dyn ProcessExit>,
        deadline: Duration,
    ) -> QuitRequester {
        QuitRequester {
            shared: Arc::new(QuitShared {
                stopper,
                tray_icon,
                process_exit,
                deadline,
                state: Mutex::new(QuitState {
                    limit: Limit::NotStarted,
                    started_at: None,
                }),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, QuitState> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Any thread; never waits. The first call starts the time limit; every call ends the
    /// message loop.
    pub fn request(&self, reason: QuitReason) {
        if self.start_deadline() {
            info!(?reason, "the core quits");
        }
        self.end_message_loop();
    }

    /// `true` only for the call that starts the limit: T0 is now, and a thread ends the process
    /// when the Core is not finished after the deadline. A thread that cannot be created costs
    /// one warning, and the Quit goes on without a limit.
    pub fn start_deadline(&self) -> bool {
        let mut state = self.lock();
        if !matches!(state.limit, Limit::NotStarted) {
            return false;
        }
        state.started_at = Some(Instant::now());
        let (finish, finished) = mpsc::channel();
        let requester = self.clone();
        let deadline = self.shared.deadline;
        let spawned = thread::Builder::new()
            .name(QUIT_DEADLINE_THREAD_NAME.to_owned())
            .spawn(move || {
                if matches!(
                    finished.recv_timeout(deadline),
                    Err(RecvTimeoutError::Timeout)
                ) {
                    requester.end_process();
                }
            });
        state.limit = match spawned {
            Ok(thread) => Limit::Running {
                finish: Some(finish),
                thread: Some(thread),
            },
            Err(error) => {
                warn!(%error, "the quit's time limit cannot be started; the core quits without one");
                Limit::Running {
                    finish: None,
                    thread: None,
                }
            }
        };
        true
    }

    /// Ends the message loop and closes an open menu. The loop looks at the stop after every
    /// message, so a click handled after the close message opens no menu: the order matters.
    pub fn end_message_loop(&self) {
        self.shared.stopper.stop();
        self.shared.tray_icon.close_menu();
    }

    /// The whole deadline before T0, what is left of it after, zero past it.
    pub fn time_left(&self) -> Duration {
        match self.lock().started_at {
            Some(started_at) => self.shared.deadline.saturating_sub(started_at.elapsed()),
            None => self.shared.deadline,
        }
    }

    /// The Core ended in time. The deadline thread has ended when this returns; afterwards
    /// nothing can end the process.
    pub fn finish(&self) {
        let (finish, thread) = {
            let mut state = self.lock();
            match std::mem::replace(&mut state.limit, Limit::Over) {
                Limit::Running { finish, thread } => (finish, thread),
                Limit::NotStarted | Limit::Over => (None, None),
            }
        };
        if let Some(finish) = finish {
            let _ = finish.send(());
        }
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Only the first call of all callers, the deadline thread included, ends the process; it is
    /// the last resort, so it does not wait for anything.
    pub fn end_process(&self) {
        {
            let mut state = self.lock();
            if matches!(state.limit, Limit::Over) {
                return;
            }
            // Dropping the sender ends a thread that still waits; the thread is not joined, as it
            // may be the caller.
            state.limit = Limit::Over;
        }
        warn!("the core did not quit cleanly; the process is ended");
        self.shared.process_exit.exit_now();
    }
}

/// What a running Core has to end, and the one order to end it in.
pub struct CoreParts {
    // First, so a drop without `shut_down` ends it first: no late resume lights a Screen that is
    // being given up.
    power_subscription: Option<Box<dyn PowerEventSubscription>>,
    stop_engine: oneshot::Sender<()>,
    engine_thread: JoinHandle<()>,
    screen_thread: ScreenThread,
    claimed: ClaimedDataFolder,
}

impl CoreParts {
    pub fn new(
        power_subscription: Option<Box<dyn PowerEventSubscription>>,
        stop_engine: oneshot::Sender<()>,
        engine_thread: JoinHandle<()>,
        screen_thread: ScreenThread,
        claimed: ClaimedDataFolder,
    ) -> CoreParts {
        CoreParts {
            power_subscription,
            stop_engine,
            engine_thread,
            screen_thread,
            claimed,
        }
    }

    pub fn screen(&self) -> &ScreenHandle {
        self.screen_thread.handle()
    }

    /// The Screen comes first: it is what a Quit is for, and anything after it that hangs must
    /// not keep it lit. Every step runs whatever the one before did. Nothing in it may handle
    /// window messages. A new part of the Core adds its step after the Screen.
    pub fn shut_down(self, screen_limit: Duration) -> Result<(), CoreError> {
        let CoreParts {
            power_subscription,
            stop_engine,
            engine_thread,
            screen_thread,
            claimed,
        } = self;
        // Told, not waited for: it ends while the Screen is being made Dark.
        let _ = stop_engine.send(());
        let is_screen_stopped = screen_thread.darken_and_stop(DARK_SCREEN_METHOD, screen_limit);
        // After the Screen: a late resume then does nothing, and a suspend call that is running
        // has returned.
        drop(power_subscription);
        let join_result = engine_thread.join();
        drop(claimed);
        if !is_screen_stopped {
            Err(CoreError::ScreenStopTimedOut)
        } else if join_result.is_err() {
            Err(CoreError::EngineStopped)
        } else {
            Ok(())
        }
    }
}
