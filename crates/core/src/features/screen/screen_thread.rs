// The one thread that owns the Screen transport and writes to the Screen.

use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{error, info, warn};

use crate::constants::screen::{SCREEN_STOP_LIMIT, SCREEN_THREAD_NAME};
use crate::features::screen::dark_screen::turn_dark;
use crate::features::screen::frame_sender::{LastSentFrame, send_frame};
use crate::features::screen::native_frame::rotate_to_native;
use crate::features::screen::redraw_schedule::RedrawSchedule;
use crate::features::screen::revision_a_driver::RevisionADriver;
use crate::features::screen::screen_connector::{ScreenConnector, prepare_screen};
use crate::features::screen::screen_search::ScreenSearch;
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::platform::PlugWatch;
use crate::types::frame::{Frame, NativeFrame};
use crate::types::screen::{
    Brightness, DarkScreenMethod, FrameSendOutcome, HelloReply, PlugEvent, PlugEventHandler,
    ScreenStatus,
};

const UNPLUGGED_REASON: &str = "the screen was unplugged";
const PANIC_REASON: &str = "the screen thread panicked";

/// What a sleep or a wake-up of the PC leaves; the latest replaces one not yet handled.
#[derive(Debug, Clone, Copy)]
enum PowerRequest {
    Darken(DarkScreenMethod),
    Light,
}

/// What others leave for the screen thread. Locked for a pointer swap, never during a write.
struct Inbox {
    frame: Option<Frame>,
    is_stop_requested: bool,
    /// Set by the thread just before it sleeps; every publish and request clears it.
    is_idle: bool,
    is_stopped: bool,
    is_search_requested: bool,
    is_unplugged: bool,
    power_request: Option<PowerRequest>,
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

    /// The Screen goes Dark, its port is closed, and both stay so until `light_screen`. Never
    /// waits; `wait_until_idle` tells when it is done. After `stop` it does nothing.
    pub fn darken_screen(&self, method: DarkScreenMethod) {
        self.leave_power_request(PowerRequest::Darken(method));
    }

    /// Connects afresh and redraws the newest Frame, also when the Screen was not Dark: Windows
    /// does not announce every sleep. A repeat within `RESUME_MERGE_WINDOW` only looks for the
    /// Screen if there is no connection. Never waits; after `stop` it does nothing.
    pub fn light_screen(&self) {
        self.leave_power_request(PowerRequest::Light);
    }

    fn leave_power_request(&self, request: PowerRequest) {
        {
            let mut inbox = self.shared.lock();
            if inbox.is_stop_requested || inbox.is_stopped {
                return;
            }
            inbox.is_idle = false;
            inbox.power_request = Some(request);
        }
        self.shared.arrived.notify_one();
    }

    fn request_stop(&self, darken_method: Option<DarkScreenMethod>) {
        {
            let mut inbox = self.shared.lock();
            if let Some(method) = darken_method {
                inbox.power_request = Some(PowerRequest::Darken(method));
            }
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
/// callback hears of every change of status. `recovery_interval` is the time between two Recovery
/// redraws, `None` for never.
pub fn spawn_screen_thread(
    connector: Box<dyn ScreenConnector>,
    brightness: Brightness,
    recovery_interval: Option<Duration>,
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
            power_request: None,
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
                recovery_interval,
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
        self.stop_within(None, SCREEN_STOP_LIMIT);
    }

    /// Finishes the command in flight, makes the Screen Dark, closes the port and joins the
    /// thread. The darken and the stop are left in one lock of the inbox, so no `light_screen`
    /// can come between them.
    ///
    /// `true`: the thread ended, so the port is closed. `false`: given up after `limit`; the
    /// thread then ends by itself when its stuck call returns.
    pub fn darken_and_stop(mut self, method: DarkScreenMethod, limit: Duration) -> bool {
        self.stop_within(Some(method), limit)
    }

    fn stop_within(&mut self, method: Option<DarkScreenMethod>, limit: Duration) -> bool {
        let Some(join_handle) = self.join_handle.take() else {
            return true;
        };
        self.handle.request_stop(method);
        let shared = &self.handle.shared;
        let (_inbox, result) = shared
            .became_idle
            .wait_timeout_while(shared.lock(), limit, |inbox| !inbox.is_stopped)
            .unwrap_or_else(PoisonError::into_inner);
        if result.timed_out() {
            warn!("the screen thread did not stop in time; the port may still be open");
            false
        } else {
            let _ = join_handle.join();
            true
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
    schedule: RedrawSchedule,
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
    power_request: Option<PowerRequest>,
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
    recovery_interval: Option<Duration>,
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
        schedule: RedrawSchedule::new(recovery_interval),
        reported: None,
        last_logged_reason: None,
        last_reply: None,
    };
    loop {
        let work = state.wait_for_work();
        if work.is_stop_requested {
            // A darken that came with the stop is done first; a light is dropped.
            if let Some(PowerRequest::Darken(method)) = work.power_request {
                let _ = catch_unwind(AssertUnwindSafe(|| state.darken(method)));
            }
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
    /// Sleeps only while the inbox is empty and nothing is due. Dark: until something arrives.
    /// Without a transport: until the next attempt. With one: until the Recovery redraw, if any.
    fn wait_for_work(&self) -> Work {
        let shared = &*self.shared;
        let has_transport = self.transport.is_some();
        let mut inbox = shared.lock();
        loop {
            let has_input = inbox.is_stop_requested
                || inbox.frame.is_some()
                || inbox.is_search_requested
                || inbox.is_unplugged
                || inbox.power_request.is_some();
            let now = Instant::now();
            let wake_at = if self.schedule.is_dark() {
                None
            } else if has_transport {
                self.schedule.next_recovery_redraw()
            } else {
                Some(self.search.next_attempt_at())
            };
            let is_due = !self.schedule.is_dark()
                && if has_transport {
                    self.is_frame_unsent || wake_at.is_some_and(|at| now >= at)
                } else {
                    self.search.is_due(now)
                };
            if has_input || is_due {
                break;
            }
            inbox.is_idle = true;
            shared.became_idle.notify_all();
            inbox = match wake_at {
                Some(at) => {
                    shared
                        .arrived
                        .wait_timeout(inbox, at.saturating_duration_since(now))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => shared
                    .arrived
                    .wait(inbox)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
        inbox.is_idle = false;
        Work {
            frame: inbox.frame.take(),
            is_stop_requested: inbox.is_stop_requested,
            is_search_requested: mem::take(&mut inbox.is_search_requested),
            is_unplugged: mem::take(&mut inbox.is_unplugged),
            power_request: inbox.power_request.take(),
        }
    }

    /// At most one attempt or one `send_frame`, so a stop is seen between two.
    fn run_pass(&mut self, work: Work) {
        if let Some(frame) = work.frame {
            rotate_to_native(&frame, &mut self.newest);
            self.has_newest = true;
            self.is_frame_unsent = true;
        }
        match work.power_request {
            Some(PowerRequest::Darken(method)) => self.darken(method),
            Some(PowerRequest::Light) => self.light(),
            None => {}
        }
        if work.is_unplugged && self.transport.is_some() {
            self.fail(UNPLUGGED_REASON.to_owned(), ScreenStatus::Searching);
        }
        if self.schedule.is_dark() {
            return;
        }
        if self.transport.is_none() {
            if work.is_search_requested {
                self.search.restart(Instant::now());
            }
            if self.search.is_due(Instant::now()) {
                self.attempt();
            }
            return;
        }
        let is_recovery_due = self
            .schedule
            .next_recovery_redraw()
            .is_some_and(|at| Instant::now() >= at);
        if self.has_newest && is_recovery_due {
            info!("redrawing the whole picture to repair what the screen shows");
            self.last_sent.forget();
            self.is_frame_unsent = true;
        }
        if self.is_frame_unsent {
            self.send();
        }
    }

    /// Dark and no port, until `light`. A failing command only costs a log line.
    fn darken(&mut self, method: DarkScreenMethod) {
        if self.schedule.is_dark() {
            return;
        }
        self.schedule.record_dark();
        if let Some(mut transport) = self.transport.take() {
            let result = turn_dark(
                &self.driver,
                transport.as_mut(),
                method,
                &mut self.last_sent,
                &mut self.pixels,
            );
            if let Err(error) = result {
                warn!(%error, "could not make the screen dark; its port is closed anyway");
            }
        }
        self.last_sent.forget();
        self.is_frame_unsent = self.has_newest;
    }

    /// Connects afresh unless this is a repeat of a light just done.
    fn light(&mut self) {
        let now = Instant::now();
        if self.schedule.take_light(now) {
            self.transport = None;
            self.last_sent.forget();
            self.is_frame_unsent = self.has_newest;
        }
        if self.transport.is_none() {
            self.search.restart(now);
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
        let is_full_redraw = self.last_sent.known().is_none();
        let shared = &*self.shared;
        let result = send_frame(
            &self.driver,
            transport.as_mut(),
            &mut self.last_sent,
            &self.newest,
            &mut self.pixels,
            || {
                let inbox = shared.lock();
                inbox.is_stop_requested || inbox.power_request.is_some()
            },
        );
        match result {
            Ok(FrameSendOutcome::Finished) => {
                self.is_frame_unsent = false;
                if is_full_redraw {
                    self.schedule.record_full_redraw(Instant::now());
                }
                self.succeed();
            }
            Ok(FrameSendOutcome::Interrupted) => {}
            Err(error) => self.fail(error.to_string(), ScreenStatus::Searching),
        }
    }

    /// A connection that works: the delays start over.
    fn succeed(&mut self) {
        self.search.restart(Instant::now());
        // A failure was logged: its end is logged too.
        let was_failing = self.last_logged_reason.take().is_some();
        let status = self.connector.connected_status();
        if was_failing || self.reported.as_ref() != Some(&status) {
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

    /// A lost Screen is neither stored nor reported while a darken or light is pending, while
    /// dark, or just after a light; the search goes on and the first failure later reports it.
    fn report(&mut self, status: ScreenStatus) {
        if self.reported.as_ref() == Some(&status) {
            return;
        }
        let is_loss = status != self.connector.connected_status();
        if is_loss
            && (self.schedule.is_loss_withheld(Instant::now())
                || self.shared.lock().power_request.is_some())
        {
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
