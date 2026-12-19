// A Screen connector whose transport panics at a chosen write, or hangs in it.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tinypane_core::constants::screen::HELLO_REPLY;
use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};

/// The longest a hanging write blocks when nobody releases it, so no test leaves a thread for good.
const HANG_LIMIT: Duration = Duration::from_secs(60);

#[derive(Default)]
struct HangState {
    is_reached: bool,
    is_released: bool,
}

struct HangShared {
    state: Mutex<HangState>,
    changed: Condvar,
    is_transport_dropped: AtomicBool,
}

impl HangShared {
    fn lock(&self) -> MutexGuard<'_, HangState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The test's side of a hanging write.
pub struct WriteHang {
    shared: Arc<HangShared>,
}

impl WriteHang {
    /// Lets the blocked write return.
    pub fn release(&self) {
        self.shared.lock().is_released = true;
        self.shared.changed.notify_all();
    }

    /// Fails the test when the write was not reached within `timeout`.
    pub fn wait_until_reached(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.lock();
        while !state.is_reached {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the hanging write was not reached in time");
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub fn is_transport_dropped(&self) -> bool {
        self.shared.is_transport_dropped.load(Ordering::SeqCst)
    }
}

enum Fault {
    Panic(usize),
    Hang(usize, Arc<HangShared>),
}

/// Hands out a transport that accepts every write and answers HELLO, except for one write.
pub struct FaultyConnector {
    fault: Fault,
}

impl FaultyConnector {
    /// The write with this number (counted from 1 per transport) panics. Writes 1 to 3 prepare
    /// the Screen, 4 is the first draw command and 5 its first pixels.
    pub fn new(panicking_write: usize) -> FaultyConnector {
        FaultyConnector {
            fault: Fault::Panic(panicking_write),
        }
    }

    /// The write with this number blocks until `WriteHang::release`, at most 60 s.
    pub fn hanging(hanging_write: usize) -> (FaultyConnector, WriteHang) {
        let shared = Arc::new(HangShared {
            state: Mutex::new(HangState::default()),
            changed: Condvar::new(),
            is_transport_dropped: AtomicBool::new(false),
        });
        let connector = FaultyConnector {
            fault: Fault::Hang(hanging_write, Arc::clone(&shared)),
        };
        (connector, WriteHang { shared })
    }
}

impl ScreenConnector for FaultyConnector {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        let (panicking_write, hanging_write, hang) = match &self.fault {
            Fault::Panic(number) => (Some(*number), None, None),
            Fault::Hang(number, shared) => (None, Some(*number), Some(Arc::clone(shared))),
        };
        Ok(Box::new(FaultyTransport {
            write_count: AtomicUsize::new(0),
            panicking_write,
            hanging_write,
            hang,
        }))
    }
}

struct FaultyTransport {
    write_count: AtomicUsize,
    panicking_write: Option<usize>,
    hanging_write: Option<usize>,
    hang: Option<Arc<HangShared>>,
}

impl FaultyTransport {
    fn block_until_released(hang: &HangShared) {
        let deadline = Instant::now() + HANG_LIMIT;
        let mut state = hang.lock();
        state.is_reached = true;
        hang.changed.notify_all();
        while !state.is_released {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            state = hang
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl ScreenTransport for FaultyTransport {
    fn write_packet(&mut self, _bytes: &[u8]) -> Result<(), ScreenTransportError> {
        let number = self.write_count.fetch_add(1, Ordering::SeqCst) + 1;
        if self.panicking_write == Some(number) {
            panic!("the faulty transport panics in write {number}");
        }
        if self.hanging_write == Some(number)
            && let Some(hang) = &self.hang
        {
            Self::block_until_released(hang);
        }
        Ok(())
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        _timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        let length = buffer.len().min(HELLO_REPLY.len());
        buffer[..length].copy_from_slice(&HELLO_REPLY[..length]);
        Ok(())
    }
}

impl Drop for FaultyTransport {
    fn drop(&mut self) {
        if let Some(hang) = &self.hang {
            hang.is_transport_dropped.store(true, Ordering::SeqCst);
        }
    }
}
