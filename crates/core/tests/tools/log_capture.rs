// Collects what code logs, so a test can check it.

use std::fmt::{Debug, Write};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span;
use tracing::{Event, Metadata, Subscriber};

/// Runs `run` and returns its result with every event it logged, as `LEVEL field=value …`.
///
/// Sees only the calling thread: what another thread logs meanwhile is missed.
pub fn capture_logs<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let subscriber = LineSubscriber {
        lines: Arc::clone(&lines),
    };
    let result = tracing::subscriber::with_default(subscriber, run);
    let captured = std::mem::take(&mut *lines.lock().unwrap());
    (result, captured)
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
