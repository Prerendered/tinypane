// Checks the console version of the conversation against pipes that feed it lines at will.

use std::io::{self, BufReader, Cursor, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
struct ChannelRead {
    receiver: Receiver<Vec<u8>>,
    read_count: Arc<AtomicUsize>,
}

impl Read for ChannelRead {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_count.fetch_add(1, Ordering::SeqCst);
        match self.receiver.recv() {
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

/// The sender, the input, and how many times the keyboard thread called `read`: after n lines were
/// sent one by one, a count of n + 1 means the thread took all of them.
fn build_silent_input() -> (Sender<Vec<u8>>, BufReader<ChannelRead>, Arc<AtomicUsize>) {
    let (sender, receiver) = mpsc::channel();
    let read_count = Arc::new(AtomicUsize::new(0));
    let input = BufReader::new(ChannelRead {
        receiver,
        read_count: Arc::clone(&read_count),
    });
    (sender, input, read_count)
}

fn wait_for_reads(read_count: &AtomicUsize, wanted: usize) {
    let limit = Instant::now() + GENEROUS_LIMIT;
    while read_count.load(Ordering::SeqCst) < wanted {
        assert!(Instant::now() < limit, "the keyboard thread did not read");
        thread::yield_now();
    }
}

fn build_console(lines: &str) -> (ConsoleConversation<SharedOutput>, SharedOutput) {
    let output = SharedOutput::default();
    let conversation = ConsoleConversation::new(
        Cursor::new(lines.as_bytes().to_vec()),
        output.clone(),
        GENEROUS_LIMIT,
        false,
    )
    .unwrap();
    (conversation, output)
}

#[test]
fn the_prompt_is_written_and_flushed_while_the_input_is_still_silent() {
    let (sender, input, _) = build_silent_input();
    let output = SharedOutput::default();
    let mut conversation =
        ConsoleConversation::new(input, output.clone(), GENEROUS_LIMIT, true).unwrap();
    let asker = thread::spawn(move || conversation.ask("Type the number").unwrap());

    let limit = Instant::now() + GENEROUS_LIMIT;
    while !output.flushed_text().contains("Type the number: ") {
        assert!(Instant::now() < limit, "the prompt was never flushed");
        thread::yield_now();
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
fn piped_lines_given_at_once_answer_three_asks_in_order() {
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
    assert_eq!(conversation.ask("n").unwrap(), None);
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
    let mut conversation = ConsoleConversation::new(
        Cursor::new(b"1\n".to_vec()),
        BrokenOutput,
        GENEROUS_LIMIT,
        false,
    )
    .unwrap();

    assert!(conversation.tell("text").is_err());
    assert!(conversation.ask("prompt").is_err());
}

#[test]
fn a_reader_that_fails_gives_an_error_from_ask() {
    let output = SharedOutput::default();
    let mut conversation =
        ConsoleConversation::new(BufReader::new(BrokenRead), output, GENEROUS_LIMIT, false)
            .unwrap();

    assert!(conversation.ask("n").is_err());
}

#[test]
fn an_input_that_never_gives_a_line_answers_none_after_the_limit_and_says_so() {
    let (_sender, input, _) = build_silent_input();
    let output = SharedOutput::default();
    let mut conversation =
        ConsoleConversation::new(input, output.clone(), SHORT_ANSWER_LIMIT, true).unwrap();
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
    let (sender, input, _) = build_silent_input();
    let mut conversation =
        ConsoleConversation::new(input, SharedOutput::default(), GENEROUS_LIMIT, true).unwrap();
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
    let (sender, input, _) = build_silent_input();
    let conversation =
        ConsoleConversation::new(input, SharedOutput::default(), GENEROUS_LIMIT, true).unwrap();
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

/// Reads one line, then fails; sets `has_failed` just before the failure is handed over.
struct LineThenFailure {
    reads: usize,
    has_failed: Arc<AtomicBool>,
}

impl Read for LineThenFailure {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.reads == 1 {
            buffer[..2].copy_from_slice(b"1\n");
            return Ok(2);
        }
        self.has_failed.store(true, Ordering::SeqCst);
        Err(io::Error::other("the keyboard is gone"))
    }
}

fn build_keyboard_console(
    input: BufReader<ChannelRead>,
    answer_wait_limit: Duration,
) -> (ConsoleConversation<SharedOutput>, SharedOutput) {
    let output = SharedOutput::default();
    let conversation =
        ConsoleConversation::new(input, output.clone(), answer_wait_limit, true).unwrap();
    (conversation, output)
}

fn send_lines(sender: &Sender<Vec<u8>>, read_count: &AtomicUsize, lines: &[&str]) {
    for line in lines {
        sender.send(line.as_bytes().to_vec()).unwrap();
    }
    wait_for_reads(read_count, lines.len() + 1);
}

#[test]
fn at_a_keyboard_lines_taken_before_the_ask_are_thrown_away() {
    let (sender, input, read_count) = build_silent_input();
    let (mut conversation, output) = build_keyboard_console(input, SHORT_ANSWER_LIMIT);
    send_lines(&sender, &read_count, &["a\n", "b\n", "c\n"]);

    let answer = conversation.ask("n").unwrap();

    assert_eq!(answer, None);
    assert!(output.text().contains(NO_ANSWER_TEXT), "{}", output.text());
}

#[test]
fn at_a_keyboard_the_line_that_comes_after_the_prompt_is_the_answer_not_the_one_before() {
    let (sender, input, read_count) = build_silent_input();
    let (mut conversation, output) = build_keyboard_console(input, GENEROUS_LIMIT);
    send_lines(&sender, &read_count, &["early\n"]);
    let is_answered = Arc::new(AtomicBool::new(false));
    // Late lines are sent until the ask returns, so a line that happens to be stamped just before
    // the ask took its time cannot make the test depend on a race.
    let sender_thread = {
        let output = output.clone();
        let is_answered = Arc::clone(&is_answered);
        thread::spawn(move || {
            let limit = Instant::now() + GENEROUS_LIMIT;
            while !output.flushed_text().contains("n: ") {
                assert!(Instant::now() < limit, "the prompt was never flushed");
                thread::yield_now();
            }
            while !is_answered.load(Ordering::SeqCst) && Instant::now() < limit {
                sender.send(b"late\n".to_vec()).unwrap();
                thread::yield_now();
            }
            sender
        })
    };

    let answer = conversation.ask("n").unwrap();

    is_answered.store(true, Ordering::SeqCst);
    let _kept_open = sender_thread.join().unwrap();
    assert_eq!(answer, Some("late".to_owned()));
}

// A busy machine can pause the conversation between the flush and the moment it notes as the
// prompt, so the Enter would count as early. The scenario is therefore run again, up to five
// times with fresh conversations, until one gives the answer. A wrong rule throws the line away
// in every try, so it still fails; the short limit keeps even that case fast.
#[test]
fn at_a_keyboard_a_line_begun_before_the_prompt_and_ended_after_it_counts() {
    const TRIES: usize = 5;
    let mut answers = Vec::new();
    for _ in 0..TRIES {
        let (sender, input, read_count) = build_silent_input();
        let (mut conversation, output) = build_keyboard_console(input, SHORT_ANSWER_LIMIT);
        send_lines(&sender, &read_count, &["1"]);
        let sender_thread = {
            let output = output.clone();
            thread::spawn(move || {
                let limit = Instant::now() + GENEROUS_LIMIT;
                while !output.flushed_text().contains("n: ") {
                    assert!(Instant::now() < limit, "the prompt was never flushed");
                    thread::yield_now();
                }
                sender.send(b"\n".to_vec()).unwrap();
                sender
            })
        };

        let answer = conversation.ask("n").unwrap();

        let _kept_open = sender_thread.join().unwrap();
        if answer == Some("1".to_owned()) {
            return;
        }
        answers.push(answer);
    }
    panic!("no try gave the line begun before the prompt: {answers:?}");
}

#[test]
fn at_a_keyboard_lines_before_a_closed_input_are_thrown_away_and_the_close_is_not() {
    let (sender, input, read_count) = build_silent_input();
    let (mut conversation, _) = build_keyboard_console(input, GENEROUS_LIMIT);
    sender.send(b"one\n".to_vec()).unwrap();
    sender.send(b"two\n".to_vec()).unwrap();
    drop(sender);
    wait_for_reads(&read_count, 3);

    assert_eq!(conversation.ask("n").unwrap(), None);
    assert_eq!(conversation.ask("n").unwrap(), None);
}

#[test]
fn at_a_keyboard_a_reader_that_fails_gives_an_error_also_when_it_failed_before_the_ask() {
    let has_failed = Arc::new(AtomicBool::new(false));
    let reader = LineThenFailure {
        reads: 0,
        has_failed: Arc::clone(&has_failed),
    };
    let mut conversation = ConsoleConversation::new(
        BufReader::new(reader),
        SharedOutput::default(),
        GENEROUS_LIMIT,
        true,
    )
    .unwrap();
    let limit = Instant::now() + GENEROUS_LIMIT;
    while !has_failed.load(Ordering::SeqCst) {
        assert!(Instant::now() < limit, "the reader never failed");
        thread::yield_now();
    }

    assert!(conversation.ask("n").is_err());
}

#[test]
fn at_a_keyboard_a_reader_that_fails_at_once_gives_an_error() {
    let mut conversation = ConsoleConversation::new(
        BufReader::new(BrokenRead),
        SharedOutput::default(),
        GENEROUS_LIMIT,
        true,
    )
    .unwrap();

    assert!(conversation.ask("n").is_err());
}

#[test]
fn piped_input_is_taken_line_by_line_in_order_and_ends_with_none() {
    let (sender, input, read_count) = build_silent_input();
    let mut conversation =
        ConsoleConversation::new(input, SharedOutput::default(), GENEROUS_LIMIT, false).unwrap();
    sender.send(b"first\n".to_vec()).unwrap();
    sender.send(b"second\n".to_vec()).unwrap();

    assert_eq!(conversation.ask("n").unwrap(), Some("first".to_owned()));
    assert_eq!(conversation.ask("n").unwrap(), Some("second".to_owned()));
    // Nothing sent for a third line: the thread waits in its read.
    wait_for_reads(&read_count, 3);
    drop(sender);
    assert_eq!(conversation.ask("n").unwrap(), None);
}

#[test]
fn dropping_a_keyboard_conversation_or_a_piped_one_does_not_block() {
    for is_keyboard_input in [true, false] {
        let (sender, input, read_count) = build_silent_input();
        let conversation = ConsoleConversation::new(
            input,
            SharedOutput::default(),
            GENEROUS_LIMIT,
            is_keyboard_input,
        )
        .unwrap();
        wait_for_reads(&read_count, 1);
        let (done_sender, done) = mpsc::channel();
        thread::spawn(move || {
            drop(conversation);
            let _ = done_sender.send(());
        });

        let result = done.recv_timeout(GENEROUS_LIMIT);

        assert!(
            result.is_ok(),
            "dropping blocked, keyboard: {is_keyboard_input}"
        );
        drop(sender);
    }
}
