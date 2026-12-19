// Checks the console version of the conversation against pipes that feed it lines at will.

use std::io::{self, BufReader, Cursor, Read, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tinypane_core::constants::bring_up_test::NO_ANSWER_TEXT;
use tinypane_core::features::screen::bring_up_conversation::{
    BringUpConversation, ConsoleConversation,
};

const GENEROUS_LIMIT: Duration = Duration::from_secs(10);
const SHORT_ANSWER_LIMIT: Duration = Duration::from_millis(200);

/// What was written, and how much of it was flushed.
#[derive(Default)]
struct Written {
    bytes: Vec<u8>,
    flushed_length: usize,
}

#[derive(Clone, Default)]
struct SharedOutput(Arc<Mutex<Written>>);

impl SharedOutput {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().bytes.clone()).unwrap()
    }

    fn flushed_text(&self) -> String {
        let written = self.0.lock().unwrap();
        String::from_utf8(written.bytes[..written.flushed_length].to_vec()).unwrap()
    }
}

impl Write for SharedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut written = self.0.lock().unwrap();
        written.flushed_length = written.bytes.len();
        Ok(())
    }
}

struct BrokenOutput;

impl Write for BrokenOutput {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("the window is gone"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("the window is gone"))
    }
}

/// Blocks on every read until bytes are sent; closed when the sender is dropped.
struct ChannelRead(Receiver<Vec<u8>>);

impl Read for ChannelRead {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.recv() {
            Ok(bytes) => {
                let length = bytes.len().min(buffer.len());
                buffer[..length].copy_from_slice(&bytes[..length]);
                Ok(length)
            }
            Err(_) => Ok(0),
        }
    }
}

struct BrokenRead;

impl Read for BrokenRead {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the keyboard is gone"))
    }
}

fn build_silent_input() -> (Sender<Vec<u8>>, BufReader<ChannelRead>) {
    let (sender, receiver) = mpsc::channel();
    (sender, BufReader::new(ChannelRead(receiver)))
}

fn build_console(lines: &str) -> (ConsoleConversation<SharedOutput>, SharedOutput) {
    let output = SharedOutput::default();
    let conversation = ConsoleConversation::new(
        Cursor::new(lines.as_bytes().to_vec()),
        output.clone(),
        GENEROUS_LIMIT,
    )
    .unwrap();
    (conversation, output)
}

#[test]
fn the_prompt_is_written_and_flushed_while_the_input_is_still_silent() {
    let (sender, input) = build_silent_input();
    let output = SharedOutput::default();
    let mut conversation = ConsoleConversation::new(input, output.clone(), GENEROUS_LIMIT).unwrap();
    let asker = thread::spawn(move || conversation.ask("Type the number").unwrap());

    let limit = Instant::now() + GENEROUS_LIMIT;
    while !output.flushed_text().contains("Type the number: ") {
        assert!(Instant::now() < limit, "the prompt was never flushed");
        thread::sleep(Duration::from_millis(10));
    }
    sender.send(b"3\r\n".to_vec()).unwrap();

    assert_eq!(asker.join().unwrap(), Some("3".to_owned()));
}

#[test]
fn a_line_ending_in_carriage_return_and_line_feed_is_the_line_without_them() {
    let (mut conversation, _) = build_console("1\r\n");

    assert_eq!(conversation.ask("n").unwrap(), Some("1".to_owned()));
}

#[test]
fn blanks_around_a_line_are_removed() {
    let (mut conversation, _) = build_console("  q \t\n");

    assert_eq!(conversation.ask("n").unwrap(), Some("q".to_owned()));
}

#[test]
fn an_empty_line_is_an_empty_answer_and_not_a_closed_input() {
    let (mut conversation, _) = build_console("\n");

    assert_eq!(conversation.ask("n").unwrap(), Some(String::new()));
}

#[test]
fn three_lines_given_at_once_answer_three_asks_in_order() {
    let (mut conversation, _) = build_console("one\ntwo\nthree\n");

    let answers: Vec<Option<String>> = (0..3).map(|_| conversation.ask("n").unwrap()).collect();

    assert_eq!(
        answers,
        [
            Some("one".to_owned()),
            Some("two".to_owned()),
            Some("three".to_owned())
        ]
    );
}

#[test]
fn a_closed_input_answers_none_and_keeps_doing_so() {
    let (mut conversation, _) = build_console("last\n");

    assert_eq!(conversation.ask("n").unwrap(), Some("last".to_owned()));
    assert_eq!(conversation.ask("n").unwrap(), None);
    assert_eq!(conversation.ask("n").unwrap(), None);
}

#[test]
fn a_last_line_without_a_line_break_is_still_an_answer() {
    let (mut conversation, _) = build_console("q");

    assert_eq!(conversation.ask("n").unwrap(), Some("q".to_owned()));
}

#[test]
fn the_prompt_is_followed_by_a_colon_and_a_blank() {
    let (mut conversation, output) = build_console("1\n");

    conversation.ask("Type the number").unwrap();

    assert_eq!(output.text(), "Type the number: ");
}

#[test]
fn tell_writes_the_text_as_a_line_and_flushes_it() {
    let (mut conversation, output) = build_console("");

    conversation.tell("Now bright.").unwrap();

    assert_eq!(output.text(), "Now bright.\n");
    assert_eq!(output.flushed_text(), "Now bright.\n");
}

#[test]
fn a_writer_that_fails_gives_an_error_from_tell_and_from_ask() {
    let mut conversation =
        ConsoleConversation::new(Cursor::new(b"1\n".to_vec()), BrokenOutput, GENEROUS_LIMIT)
            .unwrap();

    assert!(conversation.tell("text").is_err());
    assert!(conversation.ask("prompt").is_err());
}

#[test]
fn a_reader_that_fails_gives_an_error_from_ask() {
    let output = SharedOutput::default();
    let mut conversation =
        ConsoleConversation::new(BufReader::new(BrokenRead), output, GENEROUS_LIMIT).unwrap();

    assert!(conversation.ask("n").is_err());
}

#[test]
fn an_input_that_never_gives_a_line_answers_none_after_the_limit_and_says_so() {
    let (_sender, input) = build_silent_input();
    let output = SharedOutput::default();
    let mut conversation =
        ConsoleConversation::new(input, output.clone(), SHORT_ANSWER_LIMIT).unwrap();
    let start = Instant::now();

    let answer = conversation.ask("n").unwrap();

    let elapsed = start.elapsed();
    assert_eq!(answer, None);
    assert!(
        elapsed >= SHORT_ANSWER_LIMIT - Duration::from_millis(20),
        "{elapsed:?}"
    );
    assert!(elapsed < GENEROUS_LIMIT, "{elapsed:?}");
    assert!(output.text().contains(NO_ANSWER_TEXT), "{}", output.text());
}

#[test]
fn a_line_that_arrives_late_but_in_time_is_the_answer() {
    let (sender, input) = build_silent_input();
    let mut conversation =
        ConsoleConversation::new(input, SharedOutput::default(), GENEROUS_LIMIT).unwrap();
    let sender_thread = thread::spawn(move || {
        thread::sleep(Duration::from_millis(1300));
        sender.send(b"2\n".to_vec()).unwrap();
        sender
    });

    let answer = conversation.ask("n").unwrap();

    assert_eq!(answer, Some("2".to_owned()));
    let _kept_open = sender_thread.join().unwrap();
}

#[test]
fn dropping_the_conversation_does_not_wait_for_a_read_that_never_ends() {
    let (sender, input) = build_silent_input();
    let conversation =
        ConsoleConversation::new(input, SharedOutput::default(), GENEROUS_LIMIT).unwrap();
    let (done_sender, done) = mpsc::channel();
    thread::spawn(move || {
        drop(conversation);
        let _ = done_sender.send(());
    });

    let result = done.recv_timeout(GENEROUS_LIMIT);

    assert!(result.is_ok(), "dropping the conversation blocked");
    drop(sender);
}

#[test]
fn wait_gives_the_person_the_time_asked_for() {
    let (mut conversation, _) = build_console("");
    let start = Instant::now();

    conversation.wait(Duration::from_millis(60));

    assert!(start.elapsed() >= Duration::from_millis(55));
}
