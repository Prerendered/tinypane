// A Screen without hardware: accepts what the real one would and rejects the rest.

use std::io::{Error, ErrorKind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::constants::screen::{
    LINK_BYTES_PER_SECOND, SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID, SIMULATED_LINK_IDLE_RESET,
    SIMULATED_PORT_NAME,
};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::features::screen::simulated_screen_state::{ProtocolViolation, SimulatedScreenState};
use crate::types::frame::NativeFrame;
use crate::types::screen::{Brightness, PlugEvent, PlugEventHandler};

/// The Screen and the PC's side of its cable. Clones are the same Screen.
///
/// The lock stands in for hardware touched from two threads; it holds none of the Core's own
/// state.
#[derive(Clone)]
pub struct SimulatedScreen {
    shared: Arc<Mutex<Shared>>,
    /// Wakes writes blocked by the write hang when it ends or the connection dies.
    hang_changed: Arc<Condvar>,
}

struct Shared {
    is_write_hanging: bool,
    blocked_write_count: usize,
    state: SimulatedScreenState,
    port_name: String,
    is_plugged: bool,
    is_asleep: bool,
    is_port_busy: bool,
    is_link_throttled: bool,
    link_free_at: Option<Instant>,
    open_connection: Option<u64>,
    connection_count: u64,
    plug_event_handler: Option<PlugEventHandler>,
}

impl Shared {
    fn is_alive(&self, connection: u64) -> bool {
        self.open_connection == Some(connection)
    }

    fn is_reachable(&self) -> bool {
        self.is_plugged && !self.is_asleep
    }

    fn unplug(&mut self) {
        self.is_plugged = false;
        self.open_connection = None;
    }
}

impl SimulatedScreen {
    /// Plugged in, awake, port free, full speed.
    pub fn new() -> SimulatedScreen {
        SimulatedScreen {
            hang_changed: Arc::new(Condvar::new()),
            shared: Arc::new(Mutex::new(Shared {
                is_write_hanging: false,
                blocked_write_count: 0,
                state: SimulatedScreenState::new(),
                port_name: SIMULATED_PORT_NAME.to_string(),
                is_plugged: true,
                is_asleep: false,
                is_port_busy: false,
                is_link_throttled: false,
                link_free_at: None,
                open_connection: None,
                connection_count: 0,
                plug_event_handler: None,
            })),
        }
    }

    /// The counterpart of `SerialTransport::connect`.
    pub fn connect(&self) -> Result<SimulatedScreenTransport, ScreenTransportError> {
        let mut shared = self.lock();
        if !shared.is_reachable() {
            return Err(ScreenTransportError::NotFound {
                vendor_id: SCREEN_VENDOR_ID,
                product_id: SCREEN_PRODUCT_ID,
            });
        }
        if shared.is_port_busy || shared.open_connection.is_some() {
            return Err(ScreenTransportError::PortBusy {
                port_name: shared.port_name.clone(),
            });
        }
        shared.connection_count += 1;
        let connection = shared.connection_count;
        shared.open_connection = Some(connection);
        shared.state.drop_reply();
        Ok(SimulatedScreenTransport {
            screen: self.clone(),
            connection,
            port_name: shared.port_name.clone(),
        })
    }

    /// Power is lost and the open connection is dead for good; reports `Unplugged`.
    pub fn unplug(&self) {
        let handler = {
            let mut shared = self.lock();
            shared.unplug();
            shared.plug_event_handler.clone()
        };
        self.hang_changed.notify_all();
        report_plug_events(handler, &[PlugEvent::Unplugged]);
    }

    /// The simulated power-cycle: powered on afresh under `port_name`; reports `Unplugged`, then
    /// `PluggedIn`.
    pub fn replug(&self, port_name: &str) {
        let handler = {
            let mut shared = self.lock();
            shared.unplug();
            shared.state.power_cycle();
            shared.port_name = port_name.to_string();
            shared.is_plugged = true;
            shared.plug_event_handler.clone()
        };
        self.hang_changed.notify_all();
        report_plug_events(handler, &[PlugEvent::Unplugged, PlugEvent::PluggedIn]);
    }

    /// `true`: from now on every write blocks before any of its bytes is taken, as a Screen that
    /// takes nothing more. `false`: a blocked write goes on as a normal one. `unplug` ends a
    /// blocked write with `Disconnected`. Reads are not affected.
    pub fn set_write_hang(&self, is_hanging: bool) {
        self.lock().is_write_hanging = is_hanging;
        self.hang_changed.notify_all();
    }

    /// A write is waiting in the hang right now.
    pub fn is_write_blocked(&self) -> bool {
        self.lock().blocked_write_count > 0
    }

    /// A later call replaces the handler. It runs on the caller's thread of `unplug` and
    /// `replug`, after the lock is released.
    pub fn set_plug_event_handler(&self, handler: PlugEventHandler) {
        self.lock().plug_event_handler = Some(handler);
    }

    /// Counts at the next `connect`; an open connection goes on working.
    pub fn set_port_busy(&self, is_busy: bool) {
        self.lock().is_port_busy = is_busy;
    }

    /// The PC sleeps; the Screen keeps power and state.
    pub fn sleep(&self) {
        self.lock().is_asleep = true;
    }

    pub fn resume(&self) {
        self.lock().is_asleep = false;
    }

    /// Every write then takes `bytes / LINK_BYTES_PER_SECOND`.
    pub fn set_link_throttled(&self, is_throttled: bool) {
        let mut shared = self.lock();
        shared.is_link_throttled = is_throttled;
        shared.link_free_at = None;
    }

    /// Command bytes are not included.
    pub fn pixel_bytes_received(&self) -> usize {
        self.lock().state.pixel_bytes_received()
    }

    pub fn protocol_violations(&self) -> u32 {
        self.lock().state.protocol_violations()
    }

    pub fn last_protocol_violation(&self) -> Option<ProtocolViolation> {
        self.lock().state.last_protocol_violation()
    }

    /// Does not bring back a desynced Screen.
    pub fn reset_counters(&self) {
        self.lock().state.reset_counters();
    }

    /// `None` until set after power-on.
    pub fn brightness(&self) -> Option<Brightness> {
        self.lock().state.brightness()
    }

    pub fn is_backlight_on(&self) -> bool {
        let shared = self.lock();
        shared.is_plugged && shared.state.is_backlight_on()
    }

    /// A live `SimulatedScreenTransport` exists.
    pub fn is_port_open(&self) -> bool {
        self.lock().open_connection.is_some()
    }

    /// A copy, in the Screen's own byte order.
    pub fn picture(&self) -> NativeFrame {
        self.lock().state.picture()
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for SimulatedScreen {
    fn default() -> SimulatedScreen {
        SimulatedScreen::new()
    }
}

/// One open connection; dropping it closes the port, and only its own connection.
pub struct SimulatedScreenTransport {
    screen: SimulatedScreen,
    connection: u64,
    port_name: String,
}

impl SimulatedScreenTransport {
    fn build_disconnected(&self) -> ScreenTransportError {
        ScreenTransportError::Disconnected {
            port_name: self.port_name.clone(),
            source: Error::from(ErrorKind::NotConnected),
        }
    }

    /// No time limit: a timed hang would make tests depend on the machine's speed. The condvar
    /// releases the lock, so inspection and control never wait for the blocked write.
    fn wait_while_hanging<'a>(&self, mut shared: MutexGuard<'a, Shared>) -> MutexGuard<'a, Shared> {
        shared.blocked_write_count += 1;
        while shared.is_write_hanging && shared.is_alive(self.connection) {
            shared = self
                .screen
                .hang_changed
                .wait(shared)
                .unwrap_or_else(PoisonError::into_inner);
        }
        shared.blocked_write_count -= 1;
        shared
    }

    fn check_connection(&self, shared: &Shared) -> Result<(), ScreenTransportError> {
        if shared.is_alive(self.connection) && !shared.is_asleep {
            Ok(())
        } else {
            Err(self.build_disconnected())
        }
    }
}

impl ScreenTransport for SimulatedScreenTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        let wake_at = {
            let mut shared = self.screen.lock();
            self.check_connection(&shared)?;
            if shared.is_write_hanging {
                shared = self.wait_while_hanging(shared);
                self.check_connection(&shared)?;
            }
            if !shared.is_link_throttled {
                shared.state.apply_write(bytes);
                return Ok(());
            }
            schedule_write(&mut shared, bytes.len())
        };
        thread::sleep(wake_at.saturating_duration_since(Instant::now()));
        let mut shared = self.screen.lock();
        self.check_connection(&shared)?;
        shared.state.apply_write(bytes);
        Ok(())
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        let mut shared = self.screen.lock();
        self.check_connection(&shared)?;
        if shared.state.take_reply(buffer) {
            Ok(())
        } else {
            Err(ScreenTransportError::TimedOut {
                port_name: self.port_name.clone(),
                timeout,
            })
        }
    }
}

impl Drop for SimulatedScreenTransport {
    fn drop(&mut self) {
        let mut shared = self.screen.lock();
        if shared.is_alive(self.connection) {
            shared.open_connection = None;
        }
    }
}

/// Books the link for a write of `byte_count` bytes and returns when it is done.
///
/// A running schedule, not a sleep per write: timer overshoot is made up by the next write.
fn schedule_write(shared: &mut Shared, byte_count: usize) -> Instant {
    let now = Instant::now();
    let start = match shared.link_free_at {
        Some(free_at) if now.saturating_duration_since(free_at) <= SIMULATED_LINK_IDLE_RESET => {
            free_at
        }
        _ => now,
    };
    let end = start + Duration::from_secs(byte_count as u64) / LINK_BYTES_PER_SECOND;
    shared.link_free_at = Some(end);
    end
}

fn report_plug_events(handler: Option<PlugEventHandler>, events: &[PlugEvent]) {
    if let Some(handler) = handler {
        for event in events {
            handler(*event);
        }
    }
}
