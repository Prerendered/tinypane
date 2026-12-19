// A person for the Bring-up test that answers from a script and never waits.

use std::io;
use std::time::Duration;

use tinypane_core::features::screen::bring_up_conversation::BringUpConversation;

type AnswerFn = Box<dyn FnMut(&str, &str) -> Option<String>>;
type WaitFn = Box<dyn FnMut(&str, Duration)>;
type TellFn = Box<dyn FnMut(&str)>;

/// Answers every question with a closure and keeps everything told and asked.
///
/// The closures may hold a clone of the `SimulatedScreen`, so a test can look at the Screen at the
/// moment a question is asked. Nothing here sleeps: a wait only calls its closure.
pub struct ScriptedConversation {
    answer: AnswerFn,
    on_wait: WaitFn,
    on_tell: TellFn,
    transcript: String,
    step_title: String,
    last_told: String,
}

impl ScriptedConversation {
    /// `answer` gets the title of the current step and the prompt; `None` is a closed input.
    ///
    /// The title is read from the last `[n of 9] <title>` line that was told or asked, and is
    /// empty before the first one.
    pub fn new(answer: impl FnMut(&str, &str) -> Option<String> + 'static) -> Self {
        ScriptedConversation {
            answer: Box::new(answer),
            on_wait: Box::new(|_, _| {}),
            on_tell: Box::new(|_| {}),
            transcript: String::new(),
            step_title: String::new(),
            last_told: String::new(),
        }
    }

    /// Called instead of sleeping, with the text of the last tell and the time asked for.
    pub fn on_wait(mut self, on_wait: impl FnMut(&str, Duration) + 'static) -> Self {
        self.on_wait = Box::new(on_wait);
        self
    }

    /// Called with every text, before it is added to the transcript.
    pub fn on_tell(mut self, on_tell: impl FnMut(&str) + 'static) -> Self {
        self.on_tell = Box::new(on_tell);
        self
    }

    /// Everything told and asked, one line each, in order.
    pub fn transcript(&self) -> &str {
        &self.transcript
    }

    fn note_step_title(&mut self, text: &str) {
        for line in text.lines() {
            let Some(rest) = line.strip_prefix('[') else {
                continue;
            };
            let Some((counter, title)) = rest.split_once("] ") else {
                continue;
            };
            if counter.contains(" of ") {
                self.step_title = title.trim().to_owned();
            }
        }
    }
}

impl BringUpConversation for ScriptedConversation {
    fn tell(&mut self, text: &str) -> io::Result<()> {
        (self.on_tell)(text);
        self.note_step_title(text);
        self.transcript.push_str(text);
        self.transcript.push('\n');
        self.last_told = text.to_owned();
        Ok(())
    }

    fn ask(&mut self, prompt: &str) -> io::Result<Option<String>> {
        self.note_step_title(prompt);
        self.transcript.push_str(prompt);
        self.transcript.push('\n');
        Ok((self.answer)(&self.step_title, prompt))
    }

    fn wait(&mut self, duration: Duration) {
        (self.on_wait)(&self.last_told, duration);
    }
}

#[test]
fn scripted_conversation_reads_the_step_title_from_the_last_step_line() {
    let mut conversation = ScriptedConversation::new(|title, _| Some(title.to_owned()));

    assert_eq!(conversation.ask("first").unwrap(), Some(String::new()));
    conversation.tell("\n[2 of 9] Blue square\nintro").unwrap();
    assert_eq!(
        conversation.ask("second").unwrap(),
        Some("Blue square".to_owned())
    );
    assert!(conversation.transcript().contains("intro\nsecond\n"));
}

#[test]
fn scripted_conversation_hands_the_last_told_text_to_a_wait() {
    let waits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = std::rc::Rc::clone(&waits);
    let mut conversation = ScriptedConversation::new(|_, _| None)
        .on_wait(move |told, duration| seen.borrow_mut().push((told.to_owned(), duration)));

    conversation.tell("Now dim.").unwrap();
    conversation.wait(Duration::from_secs(3));

    assert_eq!(
        *waits.borrow(),
        [("Now dim.".to_owned(), Duration::from_secs(3))]
    );
}
