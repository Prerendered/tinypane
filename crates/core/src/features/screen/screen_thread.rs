// The one thread that owns the Screen transport and writes to the Screen.

use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{error, info, warn};

use crate::constants::screen::{SCREEN_STOP_LIMIT, SCREEN_THREAD_NAME};
use crate::features::screen::frame_sender::{LastSentFrame, send_frame};
use crate::features::screen::native_frame::rotate_to_native;
use crate::features::screen::revision_a_driver::RevisionADriver;
use crate::features::screen::screen_connector::{ScreenConnector, prepare_screen};
use crate::features::screen::screen_search::ScreenSearch;
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::platform::PlugWatch;
use crate::types::frame::{Frame, NativeFrame};
use crate::types::screen::{
    Brightness, FrameSendOutcome, HelloReply, PlugEvent, PlugEventHandler, ScreenStatus,
};

const UNPLUGGED_REASON: &str = "the screen was unplugged";
const PANIC_REASON: &str = "the screen thread panicked";

/// What others leave for the screen thread. Locked for a pointer swap, never during a write.
struct Inbox {
    frame: Option<Frame>,
    is_stop_requested: bool,
    /// Set by the thread just before it sleeps; every publish and request clears it.
    is_idle: bool,
    is_stopped: bool,
    is_search_requested: bool,
    is_unplugged: bool,
    /// The last status reported.
    status: ScreenStatus,
}

struct Shared {
    inbox: Mutex<Inbox>,
    arrived: Condvar,
    became_idle: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How anything but the screen thread reaches the Screen: it leaves Frames and requests, and
/// never waits for a write.
#[derive(Clone)]
pub struct ScreenHandle {
    shared: Arc<Shared>,
}

impl ScreenHandle {
    /// Replaces the Frame in the slot; the thread draws the newest one it finds.
    pub fn publish_frame(&self, frame: Frame) {
        let replaced = {
            let mut inbox = self.shared.lock();
            inbox.is_idle = false;
            inbox.frame.replace(frame)
        };
        self.shared.arrived.notify_one();
        drop(replaced);
    }

    /// Blocks the caller until the thread has nothing left to do, or has stopped.
    ///
    /// True does not mean a picture is shown: without a transport the thread is idle too. Never
    /// call it from the Engine.
    pub fn wait_until_idle(&self, timeout: Duration) -> bool {
        let (_inbox, result) = self
            .shared
            .became_idle
            .wait_timeout_while(self.shared.lock(), timeout, |inbox| {
                !(inbox.is_idle || inbox.is_stopped)
            })
            .unwrap_or_else(PoisonError::into_inner);
        !result.timed_out()
    }

    /// The last status reported; `Searching` before the first.
    pub fn screen_status(&self) -> ScreenStatus {
        self.shared.lock().status.clone()
    }

    /// "Look for the Screen now." Never waits; several before the thread acts merge into one.
    /// Without a transport the delays start over and one attempt runs at once; with one it does
    /// nothing. After `stop` it does nothing.
    pub fn request_search(&self) {
        {
            let mut inbox = self.shared.lock();
            if inbox.is_stop_requested || inbox.is_stopped {
                return;
            }
            inbox.is_idle = false;
            inbox.is_search_requested = true;
        }
        self.shared.arrived.notify_one();
    }

    fn request_stop(&self) {
        {
            let mut inbox = self.shared.lock();
            inbox.is_stop_requested = true;
            inbox.is_idle = false;
        }
        self.shared.arrived.notify_one();
    }
}

pub struct ScreenThread {
    handle: ScreenHandle,
    join_handle: Option<JoinHandle<()>>,
}

/// The thread searches for the Screen by its USB ids with growing delays and never gives up; the
/// callback hears of every change of status.
pub fn spawn_screen_thread(
    connector: Box<dyn ScreenConnector>,
    brightness: Brightness,
    on_status_change: impl FnMut(ScreenStatus) + Send + 'static,
) -> std::io::Result<ScreenThread> {
    let shared = Arc::new(Shared {
        inbox: Mutex::new(Inbox {
            frame: None,
            is_stop_requested: false,
            is_idle: false,
            is_stopped: false,
            is_search_requested: false,
            is_unplugged: false,
            status: ScreenStatus::Searching,
        }),
        arrived: Condvar::new(),
        became_idle: Condvar::new(),
    });
    let thread_shared = Arc::clone(&shared);
    let join_handle = thread::Builder::new()
        .name(SCREEN_THREAD_NAME.to_owned())
        .spawn(move || {
            run_screen_thread(
                &thread_shared,
                connector,
                brightness,
                Box::new(on_status_change),
            )
        })?;
    Ok(ScreenThread {
        handle: ScreenHandle { shared },
        join_handle: Some(join_handle),
    })
}

impl ScreenThread {
    pub fn handle(&self) -> &ScreenHandle {
        &self.handle
    }

    /// Finishes the command in flight, closes the port and joins the thread.
    ///
    /// Gives up after `SCREEN_STOP_LIMIT`; the thread then ends by itself when its stuck call
    /// returns, as the stop request stays set.
    pub fn stop(mut self) {
        self.stop_thread();
    }

    fn stop_thread(&mut self) {
        let Some(join_handle) = self.join_handle.take() else {
            return;
        };
        self.handle.request_stop();
        let shared = &self.handle.shared;
        let (_inbox, result) = shared
            .became_idle
            .wait_timeout_while(shared.lock(), SCREEN_STOP_LIMIT, |inbox| !inbox.is_stopped)
            .unwrap_or_else(PoisonError::into_inner);
        if result.timed_out() {
            warn!("the screen thread did not stop in time; the port may still be open");
        } else {
            let _ = join_handle.join();
        }
    }
}

impl Drop for ScreenThread {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

/// Set last of everything the thread does, a panic included, so waiters never hang.
struct StoppedGuard(Arc<Shared>);

impl Drop for StoppedGuard {
    fn drop(&mut self) {
        self.0.lock().is_stopped = true;
        self.0.became_idle.notify_all();
    }
}

struct ThreadState {
    shared: Arc<Shared>,
    connector: Box<dyn ScreenConnector>,
    driver: RevisionADriver,
    on_status_change: Box<dyn FnMut(ScreenStatus) + Send>,
    transport: Option<Box<dyn ScreenTransport>>,
    // After the transport, so the watch is dropped once the transport is closed.
    plug_watch: Option<PlugWatch>,
    brightness: Brightness,
    newest: NativeFrame,
    has_newest: bool,
    last_sent: LastSentFrame,
    pixels: Vec<u8>,
    /// The newest Frame is not completely on the Screen.
    is_frame_unsent: bool,
    search: ScreenSearch,
    reported: Option<ScreenStatus>,
    last_logged_reason: Option<String>,
    last_reply: Option<HelloReply>,
}

/// What the thread took from the inbox in one lock.
struct Work {
    frame: Option<Frame>,
    is_stop_requested: bool,
    is_search_requested: bool,
    is_unplugged: bool,
}

fn build_plug_handler(shared: &Arc<Shared>) -> PlugEventHandler {
    let shared = Arc::clone(shared);
    Arc::new(move |event| {
        {
            let mut inbox = shared.lock();
            inbox.is_idle = false;
            inbox.is_search_requested = true;
            if event == PlugEvent::Unplugged {
                inbox.is_unplugged = true;
            }
        }
        shared.arrived.notify_one();
    })
}

fn run_screen_thread(
    shared: &Arc<Shared>,
    connector: Box<dyn ScreenConnector>,
    brightness: Brightness,
    on_status_change: Box<dyn FnMut(ScreenStatus) + Send>,
) {
    // First local, so it drops last: after the transport and the Plug watch are gone.
    let _stopped_guard = StoppedGuard(Arc::clone(shared));
    // Before the first attempt, so no Plug event after it is missed.
    let plug_watch = match connector.watch_plug_events(build_plug_handler(shared)) {
        Ok(plug_watch) => plug_watch,
        Err(error) => {
            warn!(%error, "could not watch for the screen being plugged in or out; the search goes on");
            None
        }
    };
    let mut state = ThreadState {
        shared: Arc::clone(shared),
        connector,
        driver: RevisionADriver,
        on_status_change,
        transport: None,
        plug_watch,
        brightness,
        newest: NativeFrame::default(),
        has_newest: false,
        last_sent: LastSentFrame::new(),
        pixels: Vec::new(),
        is_frame_unsent: false,
        search: ScreenSearch::new(Instant::now()),
        reported: None,
        last_logged_reason: None,
        last_reply: None,
    };
    loop {
        let work = state.wait_for_work();
        if work.is_stop_requested {
            break;
        }
        let pass = catch_unwind(AssertUnwindSafe(|| state.run_pass(work)));
        if pass.is_err() {
            state.fail(PANIC_REASON.to_owned(), ScreenStatus::Searching);
        }
    }
    state.transport = None;
    // Dropping waits for a running handler, which only takes the inbox lock for a moment; this
    // thread holds no lock here.
    state.plug_watch = None;
}

impl ThreadState {
    /// Sleeps only while the inbox is empty and nothing is due: with a transport until something
    /// arrives, without one until the next attempt is due.
    fn wait_for_work(&self) -> Work {
        let shared = &*self.shared;
        let has_transport = self.transport.is_some();
        let mut inbox = shared.lock();
        loop {
            let has_input = inbox.is_stop_requested
                || inbox.frame.is_some()
                || inbox.is_search_requested
                || inbox.is_unplugged;
            let now = Instant::now();
            let is_due = if has_transport {
                self.is_frame_unsent
            } else {
                self.search.is_due(now)
            };
            if has_input || is_due {
                break;
            }
            inbox.is_idle = true;
            shared.became_idle.notify_all();
            inbox = if has_transport {
                shared
                    .arrived
                    .wait(inbox)
                    .unwrap_or_else(PoisonError::into_inner)
            } else {
                let wait = self.search.next_attempt_at().saturating_duration_since(now);
                shared
                    .arrived
                    .wait_timeout(inbox, wait)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            };
        }
        inbox.is_idle = false;
        Work {
            frame: inbox.frame.take(),
            is_stop_requested: inbox.is_stop_requested,
            is_search_requested: mem::take(&mut inbox.is_search_requested),
            is_unplugged: mem::take(&mut inbox.is_unplugged),
        }
    }

    /// At most one attempt or one `send_frame`, so a stop is seen between two.
    fn run_pass(&mut self, work: Work) {
        if let Some(frame) = work.frame {
            rotate_to_native(&frame, &mut self.newest);
            self.has_newest = true;
            self.is_frame_unsent = true;
        }
        if work.is_unplugged && self.transport.is_some() {
            self.fail(UNPLUGGED_REASON.to_owned(), ScreenStatus::Searching);
        }
        if self.transport.is_none() {
            if work.is_search_requested {
                self.search.restart(Instant::now());
            }
            if self.search.is_due(Instant::now()) {
                self.attempt();
            }
        } else if self.is_frame_unsent {
            self.send();
        }
    }

    fn attempt(&mut self) {
        let attempt = self.connector.open_transport().map_err(|error| {
            let status = match &error {
                ScreenTransportError::PortBusy { port_name } => ScreenStatus::PortBusy {
                    port_name: port_name.clone(),
                },
                _ => ScreenStatus::Searching,
            };
            (error.to_string(), status)
        });
        let attempt = attempt.and_then(|mut transport| {
            match prepare_screen(&self.driver, transport.as_mut(), self.brightness) {
                Ok(reply) => Ok((transport, reply)),
                Err(error) => Err((error.to_string(), ScreenStatus::Searching)),
            }
        });
        match attempt {
            Ok((transport, reply)) => {
                self.transport = Some(transport);
                self.last_reply = Some(reply);
                if self.has_newest {
                    self.is_frame_unsent = true;
                } else {
                    self.succeed();
                }
            }
            Err((reason, status)) => self.fail(reason, status),
        }
    }

    fn send(&mut self) {
        let Some(transport) = self.transport.as_mut() else {
            return;
        };
        let shared = &*self.shared;
        let result = send_frame(
            &self.driver,
            transport.as_mut(),
            &mut self.last_sent,
            &self.newest,
            &mut self.pixels,
            || shared.lock().is_stop_requested,
        );
        match result {
            Ok(FrameSendOutcome::Finished) => {
                self.is_frame_unsent = false;
                self.succeed();
            }
            Ok(FrameSendOutcome::Interrupted) => {}
            Err(error) => self.fail(error.to_string(), ScreenStatus::Searching),
        }
    }

    /// A connection that works: the delays start over.
    fn succeed(&mut self) {
        self.search.restart(Instant::now());
        self.last_logged_reason = None;
        let status = self.connector.connected_status();
        if self.reported.as_ref() != Some(&status) {
            info!(reply = ?self.last_reply, "connected to the screen");
        }
        self.report(status);
    }

    /// Every way to have no Screen ends here: the next attempt is at least a delay away.
    fn fail(&mut self, reason: String, status: ScreenStatus) {
        self.transport = None;
        self.last_sent.forget();
        self.is_frame_unsent = self.has_newest;
        self.search.record_failure(Instant::now());
        if self.last_logged_reason.as_deref() != Some(reason.as_str()) {
            warn!(reason, "no connection to the screen; the search goes on");
            self.last_logged_reason = Some(reason);
        }
        self.report(status);
    }

    fn report(&mut self, status: ScreenStatus) {
        if self.reported.as_ref() == Some(&status) {
            return;
        }
        self.reported = Some(status.clone());
        self.shared.lock().status = status.clone();
        let call = catch_unwind(AssertUnwindSafe(|| (self.on_status_change)(status)));
        if call.is_err() {
            error!("the screen status callback panicked; the connection is kept");
        }
    }
}
