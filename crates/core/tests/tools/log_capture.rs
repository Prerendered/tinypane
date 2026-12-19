// Collects what code logs, so a test can check it.

use std::fmt::{Debug, Write};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span;
use tracing::{Event, Metadata, Subscriber};

/// Runs `run` and returns its result with every event it logged, oldest first.
///
/// One event is one line: `WARN message=port is busy port_name="COM9" attempt=3 error=denied`.
/// The level comes first, then `message`, then the fields in the order they were written. A text
/// field and a `?` field are in their `Debug` form, so text is quoted and a line break in it
/// shows as `\n`; `message` and a `%` field are unquoted.
///
/// Sees only the calling thread: what another thread logs meanwhile is missed.
pub fn capture_logs<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let subscriber = LineSubscriber {
        lines: Arc::clone(&lines),
    };
    // With a single live subscriber, tracing asks only the thread that reaches a log line first
    // and caches its answer for every thread: a thread without a subscriber would switch the
    // line off for the capturing one. A second live subscriber makes it ask every one.
    let second_dispatch = tracing::Dispatch::new(LineSubscriber {
        lines: Arc::new(Mutex::new(Vec::new())),
    });
    let result = tracing::subscriber::with_default(subscriber, run);
    drop(second_dispatch);
    let captured = std::mem::take(&mut *lines.lock().unwrap());
    (result, captured)
}

/// Like `capture_logs`, but for every thread of the process, from now on.
///
/// The process-wide default subscriber can be set once, so call this only in a test that runs
/// in a process of its own. The lines have the form `capture_logs` gives.
pub fn install_log_capture() -> Arc<Mutex<Vec<String>>> {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let subscriber = LineSubscriber {
        lines: Arc::clone(&lines),
    };
    tracing::subscriber::set_global_default(subscriber)
        .expect("another subscriber is already the default of this process");
    lines
}

struct LineSubscriber {
    lines: Arc<Mutex<Vec<String>>>,
}

impl Subscriber for LineSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    // Spans are not recorded, so they can all share one id.
    fn new_span(&self, _attributes: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _span: &span::Id, _values: &span::Record<'_>) {}

    fn record_follows_from(&self, _span: &span::Id, _follows: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = LineVisitor(event.metadata().level().to_string());
        event.record(&mut line);
        self.lines.lock().unwrap().push(line.0);
    }

    fn enter(&self, _span: &span::Id) {}

    fn exit(&self, _span: &span::Id) {}
}

struct LineVisitor(String);

impl Visit for LineVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        write!(self.0, " {}={value:?}", field.name()).unwrap();
    }
}

#[test]
fn capture_logs_returns_the_result_and_one_line_per_event() {
    let (result, lines) = capture_logs(|| {
        tracing::warn!(
            port_name = "COM9",
            attempt = 3,
            error = %"denied",
            reason = ?"first\nsecond",
            "port is busy"
        );
        tracing::debug!("searching again");
        tracing::info!(is_connected = true);
        7
    });

    assert_eq!(result, 7);
    assert_eq!(
        lines,
        [
            r#"WARN message=port is busy port_name="COM9" attempt=3 error=denied reason="first\nsecond""#,
            "DEBUG message=searching again",
            "INFO is_connected=true",
        ]
    );
}
