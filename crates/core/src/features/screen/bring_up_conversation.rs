// How the Bring-up test talks to the person in front of the Screen.

use std::io::{self, BufRead, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use crate::constants::bring_up_test::{ANSWER_WAIT_SLICE, KEYBOARD_THREAD_NAME, NO_ANSWER_TEXT};

pub trait BringUpConversation {
    fn tell(&mut self, text: &str) -> io::Result<()>;

    /// One typed line without surrounding blanks; `None` when the input is closed or nobody
    /// answered in time.
    fn ask(&mut self, prompt: &str) -> io::Result<Option<String>>;

    /// Gives the person time to look at the Screen.
    fn wait(&mut self, duration: Duration);
}

struct ReadLine {
    outcome: io::Result<String>,
    read_at: Instant,
}

/// Reads on a thread of its own, because a read from the keyboard has no end of its own.
pub struct ConsoleConversation<Output: Write> {
    output: Output,
    lines: Receiver<ReadLine>,
    answer_wait_limit: Duration,
    is_keyboard_input: bool,
}

impl<Output: Write> ConsoleConversation<Output> {
    /// At a keyboard, a line entered before a prompt is thrown away: it answers something else.
    /// Piped input is taken line by line, one per prompt, and nothing is read ahead.
    pub fn new(
        input: impl BufRead + Send + 'static,
        output: Output,
        answer_wait_limit: Duration,
        is_keyboard_input: bool,
    ) -> io::Result<Self> {
        let lines = if is_keyboard_input {
            // No bound: a thread waiting to hand over a line would note the next one too late.
            let (sender, lines) = channel();
            spawn_reader(input, move |line| sender.send(line).is_ok())?;
            lines
        } else {
            let (sender, lines) = sync_channel(0);
            spawn_reader(input, move |line| sender.send(line).is_ok())?;
            lines
        };
        Ok(ConsoleConversation {
            output,
            lines,
            answer_wait_limit,
            is_keyboard_input,
        })
    }
}

/// `hand_over` returns false when the conversation is gone, which ends the thread.
fn spawn_reader(
    mut input: impl BufRead + Send + 'static,
    hand_over: impl Fn(ReadLine) -> bool + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name(KEYBOARD_THREAD_NAME.to_owned())
        .spawn(move || {
            loop {
                let mut line = String::new();
                let outcome = input.read_line(&mut line);
                let read_at = Instant::now();
                let outcome = match outcome {
                    Ok(0) => return,
                    Ok(_) => Ok(line),
                    Err(error) => Err(error),
                };
                let is_error = outcome.is_err();
                if !hand_over(ReadLine { outcome, read_at }) || is_error {
                    return;
                }
            }
        })?;
    Ok(())
}

impl<Output: Write> BringUpConversation for ConsoleConversation<Output> {
    fn tell(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{text}")?;
        self.output.flush()
    }

    fn ask(&mut self, prompt: &str) -> io::Result<Option<String>> {
        write!(self.output, "{prompt}: ")?;
        self.output.flush()?;
        let asked_at = Instant::now();
        let mut remaining = self.answer_wait_limit;
        while !remaining.is_zero() {
            let slice = remaining.min(ANSWER_WAIT_SLICE);
            match self.lines.recv_timeout(slice) {
                Ok(line) => {
                    let is_early = self.is_keyboard_input && line.read_at < asked_at;
                    if is_early && line.outcome.is_ok() {
                        continue;
                    }
                    return line.outcome.map(|text| Some(text.trim().to_owned()));
                }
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
