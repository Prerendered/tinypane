// A Screen connector whose every attempt a test decides.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use tinypane_core::features::screen::screen_connector::ScreenConnector;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};

type OpenAttempt =
    dyn Fn(u32) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> + Send + 'static;

/// Hands out what `open` decides for each attempt and counts the attempts.
///
/// It keeps both defaults of `ScreenConnector`: it reports no Plug events and its status is
/// `Connected`.
pub struct ScriptedConnector {
    open: Box<OpenAttempt>,
    attempts: Arc<AtomicU32>,
}

impl ScriptedConnector {
    /// `open` gets the number of the attempt, counted from 1.
    pub fn new(
        open: impl Fn(u32) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> + Send + 'static,
    ) -> ScriptedConnector {
        ScriptedConnector {
            open: Box::new(open),
            attempts: Arc::new(AtomicU32::new(0)),
        }
    }

    /// Take it before the connector moves into a thread; it counts every attempt made so far.
    pub fn attempts(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.attempts)
    }
}

impl ScreenConnector for ScriptedConnector {
    fn open_transport(&self) -> Result<Box<dyn ScreenTransport>, ScreenTransportError> {
        let number = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        (self.open)(number)
    }
}
