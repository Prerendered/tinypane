// Checks that every call to the port has an end, and that nothing else about it changes.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::bring_up_test::{PORT_HANG_REASON, PORT_THREAD_NAME};
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::features::screen::time_limited_transport::TimeLimitedTransport;

const PORT_NAME: &str = "COM9";
const HANG_LIMIT: Duration = Duration::from_secs(1);
const AT_ONCE: Duration = Duration::from_millis(800);
const LONGEST_HANG: Duration = Duration::from_secs(30);
const REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// What the inner transport saw, readable after it was handed over.
#[derive(Default)]
struct Seen {
    writes: Vec<Vec<u8>>,
    read_timeouts: Vec<Duration>,
    thread_names: Vec<Option<String>>,
}

/// Answers from queues, so a test decides what each call returns.
struct ScriptedTransport {
    seen: Arc<Mutex<Seen>>,
    write_results: VecDeque<Result<(), ScreenTransportError>>,
    read_results: VecDeque<Result<(), ScreenTransportError>>,
    reply: Vec<u8>,
    is_dropped: Arc<AtomicBool>,
}

impl ScriptedTransport {
    fn new() -> (ScriptedTransport, Arc<Mutex<Seen>>, Arc<AtomicBool>) {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let is_dropped = Arc::new(AtomicBool::new(false));
        let transport = ScriptedTransport {
            seen: Arc::clone(&seen),
            write_results: VecDeque::new(),
            read_results: VecDeque::new(),
            reply: vec![1, 2, 3],
            is_dropped: Arc::clone(&is_dropped),
        };
        (transport, seen, is_dropped)
    }
}

impl ScreenTransport for ScriptedTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        let mut seen = self.seen.lock().unwrap();
        seen.writes.push(bytes.to_vec());
        seen.thread_names
            .push(thread::current().name().map(str::to_owned));
        self.write_results.pop_front().unwrap_or(Ok(()))
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.seen.lock().unwrap().read_timeouts.push(timeout);
        let result = self.read_results.pop_front().unwrap_or(Ok(()));
        if result.is_ok() {
            let length = buffer.len().min(self.reply.len());
            buffer[..length].copy_from_slice(&self.reply[..length]);
        }
        result
    }
}

impl Drop for ScriptedTransport {
    fn drop(&mut self) {
        self.is_dropped.store(true, Ordering::SeqCst);
    }
}

/// Blocks in one call until `release` is called, at most `LONGEST_HANG`.
#[derive(Clone)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn new() -> Gate {
        Gate(Arc::new((Mutex::new(false), Condvar::new())))
    }

    fn release(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }

    fn block(&self) {
        let guard = self.0.0.lock().unwrap();
        let _ = self
            .0
            .1
            .wait_timeout_while(guard, LONGEST_HANG, |is_released| !*is_released)
            .unwrap();
    }
}

struct HangingTransport {
    gate: Gate,
    is_write_hanging: bool,
}

impl ScreenTransport for HangingTransport {
    fn write_packet(&mut self, _bytes: &[u8]) -> Result<(), ScreenTransportError> {
        if self.is_write_hanging {
            self.gate.block();
        }
        Ok(())
    }

    fn read_reply(
        &mut self,
        _buffer: &mut [u8],
        _timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        if !self.is_write_hanging {
            self.gate.block();
        }
        Ok(())
    }
}

struct SlowTransport;

impl ScreenTransport for SlowTransport {
    fn write_packet(&mut self, _bytes: &[u8]) -> Result<(), ScreenTransportError> {
        thread::sleep(Duration::from_millis(150));
        Ok(())
    }

    fn read_reply(
        &mut self,
        _buffer: &mut [u8],
        _timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        Ok(())
    }
}

struct PanickingTransport;

impl ScreenTransport for PanickingTransport {
    fn write_packet(&mut self, _bytes: &[u8]) -> Result<(), ScreenTransportError> {
        panic!("the inner transport broke on purpose");
    }

    fn read_reply(
        &mut self,
        _buffer: &mut [u8],
        _timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        Ok(())
    }
}

fn wrap(transport: impl ScreenTransport + 'static, hang_limit: Duration) -> TimeLimitedTransport {
    TimeLimitedTransport::new(Box::new(transport), PORT_NAME, hang_limit).unwrap()
}

fn disconnected() -> ScreenTransportError {
    ScreenTransportError::Disconnected {
        port_name: PORT_NAME.to_owned(),
        source: io::Error::from(io::ErrorKind::BrokenPipe),
    }
}

fn timed_out() -> ScreenTransportError {
    ScreenTransportError::TimedOut {
        port_name: PORT_NAME.to_owned(),
        timeout: REPLY_TIMEOUT,
    }
}

fn assert_hang_error(result: Result<(), ScreenTransportError>) {
    match result {
        Err(ScreenTransportError::Disconnected { port_name, source }) => {
            assert_eq!(port_name, PORT_NAME);
            assert_eq!(source.kind(), io::ErrorKind::TimedOut);
            assert_eq!(source.to_string(), PORT_HANG_REASON);
        }
        other => panic!("expected the hang error, got {other:?}"),
    }
}

#[test]
fn writes_reach_the_inner_transport_one_call_each_and_in_order() {
    let (inner, seen, _) = ScriptedTransport::new();
    let mut transport = wrap(inner, HANG_LIMIT);

    transport.write_packet(&[1]).unwrap();
    transport.write_packet(&[2, 2]).unwrap();
    transport.write_packet(&[3, 3, 3]).unwrap();

    assert_eq!(
        seen.lock().unwrap().writes,
        [vec![1], vec![2, 2], vec![3, 3, 3]]
    );
}

#[test]
fn a_reply_and_the_timeout_asked_for_pass_through() {
    let (inner, seen, _) = ScriptedTransport::new();
    let mut transport = wrap(inner, HANG_LIMIT);
    let mut buffer = [0; 3];

    transport.read_reply(&mut buffer, REPLY_TIMEOUT).unwrap();

    assert_eq!(buffer, [1, 2, 3]);
    assert_eq!(seen.lock().unwrap().read_timeouts, [REPLY_TIMEOUT]);
}

#[test]
fn the_port_is_called_from_a_thread_of_its_own_with_the_port_thread_name() {
    let (inner, seen, _) = ScriptedTransport::new();
    let mut transport = wrap(inner, HANG_LIMIT);

    transport.write_packet(&[1]).unwrap();

    let names = seen.lock().unwrap().thread_names.clone();
    assert_eq!(names, [Some(PORT_THREAD_NAME.to_owned())]);
}

#[test]
fn an_inner_timed_out_comes_back_unchanged_and_the_next_write_works() {
    let (mut inner, seen, _) = ScriptedTransport::new();
    inner.read_results.push_back(Err(timed_out()));
    let mut transport = wrap(inner, HANG_LIMIT);

    let read = transport.read_reply(&mut [0; 6], REPLY_TIMEOUT);
    let write = transport.write_packet(&[9]);

    match read {
        Err(ScreenTransportError::TimedOut { port_name, timeout }) => {
            assert_eq!(port_name, PORT_NAME);
            assert_eq!(timeout, REPLY_TIMEOUT);
        }
        other => panic!("expected TimedOut, got {other:?}"),
    }
    assert!(write.is_ok());
    assert_eq!(seen.lock().unwrap().writes, [vec![9]]);
}

#[test]
fn an_inner_disconnected_comes_back_unchanged_with_its_own_reason() {
    let (mut inner, _, _) = ScriptedTransport::new();
    inner.write_results.push_back(Err(disconnected()));
    let mut transport = wrap(inner, HANG_LIMIT);

    let result = transport.write_packet(&[1]);

    match result {
        Err(ScreenTransportError::Disconnected { port_name, source }) => {
            assert_eq!(port_name, PORT_NAME);
            assert_eq!(source.kind(), io::ErrorKind::BrokenPipe);
        }
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

#[test]
fn an_inner_error_does_not_end_the_thread_for_the_calls_after_it() {
    let (mut inner, seen, _) = ScriptedTransport::new();
    inner.write_results.push_back(Err(disconnected()));
    let mut transport = wrap(inner, HANG_LIMIT);

    let first = transport.write_packet(&[1]);
    let second = transport.write_packet(&[2]);

    assert!(first.is_err());
    assert!(second.is_ok());
    assert_eq!(seen.lock().unwrap().writes.len(), 2);
}

#[test]
fn a_slow_write_that_ends_within_the_limit_is_a_success() {
    let mut transport = wrap(SlowTransport, HANG_LIMIT);

    let result = transport.write_packet(&[1]);

    assert!(result.is_ok());
}

#[test]
fn a_write_that_blocks_forever_is_disconnected_with_the_hang_reason_after_the_limit() {
    let gate = Gate::new();
    let mut transport = wrap(
        HangingTransport {
            gate: gate.clone(),
            is_write_hanging: true,
        },
        HANG_LIMIT,
    );
    let start = Instant::now();

    let result = transport.write_packet(&[1]);

    assert!(start.elapsed() >= HANG_LIMIT - Duration::from_millis(50));
    assert_hang_error(result);
    gate.release();
}

#[test]
fn after_a_hung_write_every_call_fails_the_same_way_at_once() {
    let gate = Gate::new();
    let mut transport = wrap(
        HangingTransport {
            gate: gate.clone(),
            is_write_hanging: true,
        },
        HANG_LIMIT,
    );
    assert_hang_error(transport.write_packet(&[1]));
    let start = Instant::now();

    let write = transport.write_packet(&[2]);
    let read = transport.read_reply(&mut [0; 6], REPLY_TIMEOUT);

    assert!(start.elapsed() < AT_ONCE, "{:?}", start.elapsed());
    assert_hang_error(write);
    assert_hang_error(read);
    gate.release();
}

#[test]
fn dropping_after_a_hang_does_not_wait_for_the_call_that_hangs() {
    let gate = Gate::new();
    let mut transport = wrap(
        HangingTransport {
            gate: gate.clone(),
            is_write_hanging: true,
        },
        HANG_LIMIT,
    );
    assert_hang_error(transport.write_packet(&[1]));
    let start = Instant::now();

    drop(transport);

    assert!(start.elapsed() < AT_ONCE, "{:?}", start.elapsed());
    gate.release();
}

#[test]
fn a_read_that_blocks_forever_is_disconnected_with_the_hang_reason_after_the_limit() {
    let gate = Gate::new();
    let mut transport = wrap(
        HangingTransport {
            gate: gate.clone(),
            is_write_hanging: false,
        },
        HANG_LIMIT,
    );
    let start = Instant::now();

    let result = transport.read_reply(&mut [0; 6], REPLY_TIMEOUT);

    assert!(start.elapsed() >= HANG_LIMIT - Duration::from_millis(50));
    assert_hang_error(result);
    let later = transport.write_packet(&[1]);
    assert_hang_error(later);
    gate.release();
}

#[test]
fn a_thread_that_is_gone_makes_every_call_fail_with_the_hang_error() {
    let mut transport = wrap(PanickingTransport, HANG_LIMIT);

    let first = transport.write_packet(&[1]);
    let second = transport.read_reply(&mut [0; 6], REPLY_TIMEOUT);

    assert_hang_error(first);
    assert_hang_error(second);
}

#[test]
fn dropping_waits_until_the_inner_transport_is_dropped() {
    let (inner, _, is_dropped) = ScriptedTransport::new();
    let mut transport = wrap(inner, HANG_LIMIT);
    transport.write_packet(&[1]).unwrap();

    drop(transport);

    assert!(is_dropped.load(Ordering::SeqCst));
}

#[test]
fn dropping_a_transport_that_was_never_used_drops_the_inner_one() {
    let (inner, _, is_dropped) = ScriptedTransport::new();
    let transport = wrap(inner, HANG_LIMIT);

    drop(transport);

    assert!(is_dropped.load(Ordering::SeqCst));
}

#[test]
fn the_simulated_port_is_closed_when_the_wrapper_is_dropped_50_times_in_a_row() {
    let screen = SimulatedScreen::new();

    for round in 0..50 {
        let inner = screen.connect().unwrap_or_else(|error| {
            panic!("connect {round} failed: {error}");
        });
        let mut transport = wrap(inner, Duration::from_secs(5));
        transport.write_packet(&[0x45, 0, 0, 0, 0, 0]).unwrap();
        assert!(screen.is_port_open());

        drop(transport);

        assert!(!screen.is_port_open(), "round {round}");
    }
}

#[test]
fn a_new_transport_has_no_hung_call() {
    let (inner, _, _) = ScriptedTransport::new();
    let transport = wrap(inner, HANG_LIMIT);

    assert!(!transport.has_hung_call());
}

#[test]
fn a_call_that_ends_with_an_inner_error_is_no_hung_call() {
    let (mut inner, _, _) = ScriptedTransport::new();
    inner.read_results.push_back(Err(timed_out()));
    inner.write_results.push_back(Err(disconnected()));
    let mut transport = wrap(inner, HANG_LIMIT);

    let _ = transport.read_reply(&mut [0; 6], REPLY_TIMEOUT);
    assert!(!transport.has_hung_call());
    let _ = transport.write_packet(&[1]);
    assert!(!transport.has_hung_call());
}

#[test]
fn a_write_that_blocks_forever_is_a_hung_call() {
    let gate = Gate::new();
    let mut transport = wrap(
        HangingTransport {
            gate: gate.clone(),
            is_write_hanging: true,
        },
        HANG_LIMIT,
    );

    let _ = transport.write_packet(&[1]);

    assert!(transport.has_hung_call());
    gate.release();
}

#[test]
fn a_thread_that_is_gone_counts_as_a_hung_call() {
    let mut transport = wrap(PanickingTransport, HANG_LIMIT);

    let _ = transport.write_packet(&[1]);

    assert!(transport.has_hung_call());
}
