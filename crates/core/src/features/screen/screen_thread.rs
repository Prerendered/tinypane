// The one thread that owns the Screen transport and writes to the Screen.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tracing::{error, info, warn};

use crate::constants::screen::{SCREEN_STOP_LIMIT, SCREEN_THREAD_NAME};
use crate::features::screen::frame_sender::{LastSentFrame, send_frame};
use crate::features::screen::native_frame::rotate_to_native;
use crate::features::screen::revision_a_driver::RevisionADriver;
use crate::features::screen::screen_connector::{ScreenConnector, prepare_screen};
use crate::features::screen::screen_driver::ScreenDriverError;
use crate::features::screen::screen_transport::ScreenTransport;
use crate::types::frame::{Frame, NativeFrame};
use crate::types::screen::{Brightness, FrameSendOutcome, HelloReply};

/// What others leave for the screen thread. Locked for a pointer swap, never during a write.
struct Inbox {
    frame: Option<Frame>,
    is_stop_requested: bool,
    /// Set by the thread just before it sleeps; every publish and request clears it.
    is_idle: bool,
    is_stopped: bool,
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

/// Connects once; the thread then sleeps until a Frame or a request arrives.
pub fn spawn_screen_thread(
    connector: Box<dyn ScreenConnector>,
    brightness: Brightness,
) -> std::io::Result<ScreenThread> {
    let shared = Arc::new(Shared {
        inbox: Mutex::new(Inbox {
            frame: None,
            is_stop_requested: false,
            is_idle: false,
            is_stopped: false,
        }),
        arrived: Condvar::new(),
        became_idle: Condvar::new(),
    });
    let thread_shared = Arc::clone(&shared);
    let join_handle = thread::Builder::new()
        .name(SCREEN_THREAD_NAME.to_owned())
        .spawn(move || run_screen_thread(&thread_shared, connector, brightness))?;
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
    connector: Box<dyn ScreenConnector>,
    driver: RevisionADriver,
    transport: Option<Box<dyn ScreenTransport>>,
    brightness: Brightness,
    newest: NativeFrame,
    has_newest: bool,
    last_sent: LastSentFrame,
    pixels: Vec<u8>,
    is_frame_unfinished: bool,
}

fn run_screen_thread(
    shared: &Arc<Shared>,
    connector: Box<dyn ScreenConnector>,
    brightness: Brightness,
) {
    // First local, so it drops last: after the transport is closed.
    let _stopped_guard = StoppedGuard(Arc::clone(shared));
    let mut state = ThreadState {
        connector,
        driver: RevisionADriver,
        transport: None,
        brightness,
        newest: NativeFrame::default(),
        has_newest: false,
        last_sent: LastSentFrame::new(),
        pixels: Vec::new(),
        is_frame_unfinished: false,
    };
    connect(&mut state);
    loop {
        let (frame, is_stop_requested) = wait_for_work(shared, state.is_frame_unfinished);
        if is_stop_requested {
            break;
        }
        run_pass(&mut state, shared, frame);
    }
    state.transport = None;
}

/// Sleeps only when nothing is waiting and no Frame is unfinished.
fn wait_for_work(shared: &Shared, is_frame_unfinished: bool) -> (Option<Frame>, bool) {
    let mut inbox = shared.lock();
    while !inbox.is_stop_requested && inbox.frame.is_none() && !is_frame_unfinished {
        inbox.is_idle = true;
        shared.became_idle.notify_all();
        inbox = shared
            .arrived
            .wait(inbox)
            .unwrap_or_else(PoisonError::into_inner);
    }
    inbox.is_idle = false;
    (inbox.frame.take(), inbox.is_stop_requested)
}

fn connect(state: &mut ThreadState) {
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        let mut transport = state.connector.open_transport()?;
        let reply = prepare_screen(&state.driver, transport.as_mut(), state.brightness)?;
        Ok::<_, ScreenDriverError>((transport, reply))
    }));
    match attempt {
        Ok(Ok((transport, reply))) => {
            state.transport = Some(transport);
            log_hello_reply(reply);
        }
        Ok(Err(error)) => warn!(%error, "could not connect to the screen"),
        Err(_) => recover_from_panic(state),
    }
}

fn log_hello_reply(reply: HelloReply) {
    info!(?reply, "connected to the screen");
}

fn run_pass(state: &mut ThreadState, shared: &Shared, frame: Option<Frame>) {
    let attempt = catch_unwind(AssertUnwindSafe(|| {
        if let Some(frame) = frame {
            rotate_to_native(&frame, &mut state.newest);
            state.has_newest = true;
        }
        let Some(transport) = state.transport.as_mut() else {
            return;
        };
        if !state.has_newest {
            return;
        }
        let result = send_frame(
            &state.driver,
            transport.as_mut(),
            &mut state.last_sent,
            &state.newest,
            &mut state.pixels,
            || shared.lock().is_stop_requested,
        );
        match result {
            Ok(FrameSendOutcome::Finished) => state.is_frame_unfinished = false,
            Ok(FrameSendOutcome::Interrupted) => state.is_frame_unfinished = true,
            Err(error) => {
                warn!(%error, "writing to the screen failed; the connection is dropped");
                state.transport = None;
                state.is_frame_unfinished = false;
            }
        }
    }));
    if attempt.is_err() {
        recover_from_panic(state);
    }
}

fn recover_from_panic(state: &mut ThreadState) {
    error!("the screen thread panicked; the connection is dropped");
    state.transport = None;
    state.last_sent.forget();
    state.is_frame_unfinished = false;
}
