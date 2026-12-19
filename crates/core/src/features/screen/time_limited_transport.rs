// Gives every call to the port an end, so a write stuck in the driver cannot hang the run.

use std::io::{Error, ErrorKind};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use crate::constants::bring_up_test::{PORT_HANG_REASON, PORT_THREAD_NAME};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};

enum Request {
    Write(Vec<u8>),
    Read { length: usize, timeout: Duration },
}

type Reply = Result<Vec<u8>, ScreenTransportError>;

/// The inner transport lives on a thread of its own and does one call at a time.
///
/// A read's timeout must stay well below the hang limit, or a slow reply is reported as a hang.
pub struct TimeLimitedTransport {
    port_name: String,
    hang_limit: Duration,
    requests: Option<Sender<Request>>,
    replies: Receiver<Reply>,
    inner_dropped: Receiver<()>,
    has_hung_call: bool,
}

impl TimeLimitedTransport {
    pub fn new(
        transport: Box<dyn ScreenTransport>,
        port_name: &str,
        hang_limit: Duration,
    ) -> Result<TimeLimitedTransport, ScreenTransportError> {
        let (requests, incoming) = channel::<Request>();
        let (reply_sender, replies) = channel::<Reply>();
        let (dropped_sender, inner_dropped) = channel::<()>();
        thread::Builder::new()
            .name(PORT_THREAD_NAME.to_owned())
            .spawn(move || {
                let mut transport = transport;
                for request in incoming {
                    let reply = match request {
                        Request::Write(bytes) => {
                            transport.write_packet(&bytes).map(|()| Vec::new())
                        }
                        Request::Read { length, timeout } => {
                            let mut buffer = vec![0; length];
                            transport.read_reply(&mut buffer, timeout).map(|()| buffer)
                        }
                    };
                    if reply_sender.send(reply).is_err() {
                        break;
                    }
                }
                drop(transport);
                let _ = dropped_sender.send(());
            })
            .map_err(|source| ScreenTransportError::Disconnected {
                port_name: port_name.to_owned(),
                source,
            })?;
        Ok(TimeLimitedTransport {
            port_name: port_name.to_owned(),
            hang_limit,
            requests: Some(requests),
            replies,
            inner_dropped,
            has_hung_call: false,
        })
    }

    /// True once a call got no result in time or the thread is gone: the port may still be held.
    pub fn has_hung_call(&self) -> bool {
        self.has_hung_call
    }

    fn build_hang_error(&self) -> ScreenTransportError {
        ScreenTransportError::Disconnected {
            port_name: self.port_name.clone(),
            source: Error::new(ErrorKind::TimedOut, PORT_HANG_REASON),
        }
    }

    fn call(&mut self, request: Request) -> Reply {
        if self.has_hung_call {
            return Err(self.build_hang_error());
        }
        let is_sent = self
            .requests
            .as_ref()
            .is_some_and(|requests| requests.send(request).is_ok());
        let reply = if is_sent {
            self.replies.recv_timeout(self.hang_limit)
        } else {
            Err(RecvTimeoutError::Disconnected)
        };
        match reply {
            Ok(reply) => reply,
            Err(_) => {
                self.has_hung_call = true;
                Err(self.build_hang_error())
            }
        }
    }
}

impl ScreenTransport for TimeLimitedTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        self.call(Request::Write(bytes.to_vec())).map(|_| ())
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        let request = Request::Read {
            length: buffer.len(),
            timeout,
        };
        let bytes = self.call(request)?;
        buffer.copy_from_slice(&bytes);
        Ok(())
    }
}

impl Drop for TimeLimitedTransport {
    /// The port is exclusive and the next connect follows at once, so this waits until the
    /// inner transport is closed. After a hang it does not: the thread ends when the call does.
    fn drop(&mut self) {
        self.requests = None;
        if !self.has_hung_call {
            let _ = self.inner_dropped.recv_timeout(self.hang_limit);
        }
    }
}
