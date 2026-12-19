// How the Bring-up test talks to the person in front of the Screen.

use std::io::{self, BufRead, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::thread;
use std::time::Duration;

use crate::constants::bring_up_test::{ANSWER_WAIT_SLICE, KEYBOARD_THREAD_NAME, NO_ANSWER_TEXT};

pub trait BringUpConversation {
    fn tell(&mut self, text: &str) -> io::Result<()>;

    /// One typed line without surrounding blanks; `None` when the input is closed or nobody
    /// answered in time.
    fn ask(&mut self, prompt: &str) -> io::Result<Option<String>>;

    /// Gives the person time to look at the Screen.
    fn wait(&mut self, duration: Duration);
}

/// Reads on a thread of its own, because a read from the keyboard has no end of its own.
pub struct ConsoleConversation<Output: Write> {
    output: Output,
    lines: Receiver<io::Result<String>>,
    answer_wait_limit: Duration,
}

impl<Output: Write> ConsoleConversation<Output> {
    pub fn new(
        mut input: impl BufRead + Send + 'static,
        output: Output,
        answer_wait_limit: Duration,
    ) -> io::Result<Self> {
        let (sender, lines) = sync_channel(0);
        thread::Builder::new()
            .name(KEYBOARD_THREAD_NAME.to_owned())
            .spawn(move || {
                loop {
                    let mut line = String::new();
                    let outcome = match input.read_line(&mut line) {
                        Ok(0) => return,
                        Ok(_) => Ok(line),
                        Err(error) => Err(error),
                    };
                    let is_error = outcome.is_err();
                    if sender.send(outcome).is_err() || is_error {
                        return;
                    }
                }
            })?;
        Ok(ConsoleConversation {
            output,
            lines,
            answer_wait_limit,
        })
    }
}

impl<Output: Write> BringUpConversation for ConsoleConversation<Output> {
    fn tell(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{text}")?;
        self.output.flush()
    }

    fn ask(&mut self, prompt: &str) -> io::Result<Option<String>> {
        write!(self.output, "{prompt}: ")?;
        self.output.flush()?;
        let mut remaining = self.answer_wait_limit;
        while !remaining.is_zero() {
            let slice = remaining.min(ANSWER_WAIT_SLICE);
            match self.lines.recv_timeout(slice) {
                Ok(line) => return line.map(|line| Some(line.trim().to_owned())),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) => remaining -= slice,
            }
        }
        writeln!(self.output)?;
        self.tell(NO_ANSWER_TEXT)?;
        Ok(None)
    }

    fn wait(&mut self, duration: Duration) {
        thread::sleep(duration);
    }
}
