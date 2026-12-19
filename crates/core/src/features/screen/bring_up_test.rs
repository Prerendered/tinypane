// Walks the user through the first check of a real Screen.

use std::collections::BTreeSet;
use std::io;
use std::time::Instant;

use crate::constants::bring_up_test::{
    ANSWER_HINT, ANSWER_OR_REPEAT_HINT, BLUE, BLUE_SQUARE, BLUE_SQUARE_QUESTION, BLUE_SQUARE_STEP,
    BRIGHT_PERCENT, BRIGHT_TEXT, BRIGHTNESS_QUESTION, BRIGHTNESS_STEP, BRING_UP_BRIGHTNESS_PERCENT,
    BRING_UP_STEP_COUNT, COMING_BACK_TEXT, CUT_OFF_BYTES, CUT_OFF_QUESTION, CUT_OFF_STEP,
    DARK_QUESTION, DARK_STEP, DIM_PERCENT, DIM_TEXT, FULL_SCREEN, GOING_DARK_TEXT, GREEN,
    HELLO_REPLY_LABEL, INTRO_TEXT, LATER_HELLO_REPLY_LABEL, LINES_BOX, LINES_QUESTION, LINES_STEP,
    LINK_SPEED_LABEL, LINK_SPEED_NOTE, LOOK_AGAIN_PROMPT, LOOK_TIME, MANUAL_CHECKS_TEXT,
    MAX_BROKEN_ANSWERS_IN_A_ROW, NO_HELLO_REPLY_VALUE, PICTURE_AFTER_REPLUG_LABEL,
    PICTURE_AFTER_SLEEP_LABEL, PICTURE_AFTER_UNPLUGGING_LABEL, PICTURE_WITHOUT_UNPLUGGING_LABEL,
    PIXEL_WRITE_SIZE_FILLS, PIXEL_WRITE_SIZE_LABEL, PLUG_IN_PROMPT, PORT_AFTER_REPLUG_LABEL,
    PORT_AFTER_SLEEP_LABEL, PORT_HANG_LIMIT, PORT_HELD_AFTER_HANG_TEXT, PORT_LABEL,
    PORT_STILL_OPEN_VALUE, POWER_ON_LABEL, POWER_ON_QUESTION, RECONNECT_ATTEMPTS,
    RECONNECT_INTERVAL, RECOVERY_QUESTION, RED, RED_AFTER_REPLUG_TEXT, RED_QUESTION, RED_STEP,
    REOPEN_TEXT, REPEAT_KEY, REPLUG_PROMPT, RUN_TITLE, SKIP_KEY, SKIPPED_VALUE, SLEEP_QUESTION,
    SLEEP_STEP, STOP_KEY, STOPPED_LABEL, UNPLUG_STEP, UNPLUG_WAIT_LIMIT, WRITE_SIZE_QUESTION,
    WRITE_SIZES_STEP,
};
use crate::constants::screen::{PIXEL_CHUNK_BYTES, SCREEN_WRITE_TIMEOUT};
use crate::features::screen::bring_up_conversation::BringUpConversation;
use crate::features::screen::bring_up_pictures::{
    build_lines_pixels, build_solid_pixels, send_pixels,
};
use crate::features::screen::bring_up_report::{
    calculate_link_speed, format_error_chain, format_report, format_suspect_rows,
};
use crate::features::screen::bring_up_unplug::{UnplugOutcome, draw_until_unplugged};
use crate::features::screen::revision_a_driver::RevisionADriver;
use crate::features::screen::screen_driver::{ScreenDriver, ScreenDriverError};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use crate::features::screen::time_limited_transport::TimeLimitedTransport;
use crate::types::bring_up_test::{
    BringUpChoice, BringUpFinding, BringUpQuestion, BringUpStep, ChoiceOutcome,
};
use crate::types::frame::{DirtyRect, Rgb565};
use crate::types::screen::{Brightness, HelloReply};

/// An open connection and the name its port has.
pub struct ConnectedScreen {
    pub port_name: String,
    pub transport: Box<dyn ScreenTransport>,
}

/// One attempt per call. The type holds `dyn ScreenTransport`, so it stays here and not in
/// `types/`, which may not import a feature.
pub type ConnectScreen<'a> = dyn FnMut() -> Result<ConnectedScreen, ScreenTransportError> + 'a;

/// Each variant carries what went wrong as its source, which `main` joins onto the same line.
#[derive(Debug, thiserror::Error)]
pub enum BringUpTestError {
    #[error("no Screen was found; plug it into this PC, wait 5 seconds and run this command again")]
    NoScreen { source: ScreenTransportError },
    #[error(
        "another program is using the Screen; close it (the TURMO app, also its icon next to the clock) and run this command again"
    )]
    PortBusy { source: ScreenTransportError },
    #[error(
        "the Screen was found but could not be opened; unplug it, plug it in again and run this command again"
    )]
    CannotOpen { source: ScreenTransportError },
    #[error("cannot read from or write to this window")]
    Conversation {
        #[from]
        source: io::Error,
    },
}

/// A run that reaches its report returns `Ok`, whatever the answers were, also after `q`.
pub fn run_bring_up_test(
    connect_screen: &mut ConnectScreen<'_>,
    conversation: &mut dyn BringUpConversation,
) -> Result<(), BringUpTestError> {
    let opened =
        open_screen(connect_screen).map_err(|failed| build_first_connect_error(failed.error))?;
    let mut run = Run {
        connect_screen,
        conversation,
        screen: None,
        port_name: String::new(),
        findings: Vec::new(),
        suspect_rows: BTreeSet::new(),
        known_hello_replies: Vec::new(),
        is_every_step_answered: true,
        has_abandoned_call: false,
        broken_in_a_row: 0,
        step_title: "",
    };
    run.accept(opened);
    run.tell_start()?;
    run.run_steps()?;
    run.tell_end()
}

fn build_first_connect_error(error: ScreenTransportError) -> BringUpTestError {
    match error {
        ScreenTransportError::NotFound { .. } => BringUpTestError::NoScreen { source: error },
        ScreenTransportError::PortBusy { .. } => BringUpTestError::PortBusy { source: error },
        _ => BringUpTestError::CannotOpen { source: error },
    }
}

struct OpenedScreen {
    transport: TimeLimitedTransport,
    port_name: String,
    hello_reply: HelloReply,
}

struct FailedOpen {
    error: ScreenTransportError,
    has_hung_call: bool,
}

impl From<ScreenTransportError> for FailedOpen {
    fn from(error: ScreenTransportError) -> FailedOpen {
        FailedOpen {
            error,
            has_hung_call: false,
        }
    }
}

/// Connects, wraps the transport so no call can hang, and prepares the Screen. Draws nothing.
fn open_screen(connect_screen: &mut ConnectScreen<'_>) -> Result<OpenedScreen, FailedOpen> {
    let connected = connect_screen()?;
    let mut transport =
        TimeLimitedTransport::new(connected.transport, &connected.port_name, PORT_HANG_LIMIT)?;
    let hello_reply = prepare_screen(&mut transport).map_err(|error| FailedOpen {
        error: build_transport_error(error, &connected.port_name),
        has_hung_call: transport.has_hung_call(),
    })?;
    Ok(OpenedScreen {
        transport,
        port_name: connected.port_name,
        hello_reply,
    })
}

fn prepare_screen(transport: &mut TimeLimitedTransport) -> Result<HelloReply, ScreenDriverError> {
    let hello_reply = RevisionADriver.send_hello(transport)?;
    RevisionADriver.turn_screen_on(transport)?;
    RevisionADriver.set_brightness(transport, build_brightness(BRING_UP_BRIGHTNESS_PERCENT))?;
    Ok(hello_reply)
}

fn build_transport_error(error: ScreenDriverError, port_name: &str) -> ScreenTransportError {
    match error {
        ScreenDriverError::Transport(error) => error,
        other => ScreenTransportError::Disconnected {
            port_name: port_name.to_owned(),
            source: io::Error::other(other),
        },
    }
}

fn build_brightness(percent: u8) -> Brightness {
    // The percentages are constants within 0 to 100, so the fallback is never used.
    Brightness::from_percent(percent).unwrap_or(Brightness::DEFAULT)
}

fn format_hello_reply(hello_reply: HelloReply) -> String {
    match hello_reply {
        HelloReply::Answered(bytes) => bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" "),
        HelloReply::Missing => NO_HELLO_REPLY_VALUE.to_owned(),
    }
}

fn is_key(answer: &str, key: &str) -> bool {
    answer.eq_ignore_ascii_case(key)
}

/// Why a draw stopped: the person's window, or the Screen.
enum Interrupt {
    Conversation(io::Error),
    Screen(ScreenDriverError),
}

impl From<io::Error> for Interrupt {
    fn from(error: io::Error) -> Interrupt {
        Interrupt::Conversation(error)
    }
}

impl From<ScreenDriverError> for Interrupt {
    fn from(error: ScreenDriverError) -> Interrupt {
        Interrupt::Screen(error)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

type StepResult = Result<Flow, BringUpTestError>;

enum StepAnswer {
    Start,
    Skip,
    Stop,
}

enum Answer {
    Choice(BringUpChoice),
    Repeat,
    Stop,
}

enum Recovery {
    Recovered,
    NotRecovered,
    Stopped,
}

type Draw<'run, 'connect> = fn(&mut Run<'run, 'connect>) -> Result<(), Interrupt>;

/// Goes on with the step, or returns when the run is over.
macro_rules! proceed {
    ($flow:expr) => {
        if $flow? == Flow::Stop {
            return Ok(Flow::Stop);
        }
    };
}

struct Run<'run, 'connect> {
    connect_screen: &'run mut ConnectScreen<'connect>,
    conversation: &'run mut dyn BringUpConversation,
    screen: Option<TimeLimitedTransport>,
    port_name: String,
    findings: Vec<BringUpFinding>,
    suspect_rows: BTreeSet<u8>,
    known_hello_replies: Vec<HelloReply>,
    is_every_step_answered: bool,
    /// A closed connection had a call that never ended, so its thread may still hold the port.
    has_abandoned_call: bool,
    broken_in_a_row: u32,
    step_title: &'static str,
}

impl<'run, 'connect> Run<'run, 'connect> {
    fn accept(&mut self, opened: OpenedScreen) {
        self.screen = Some(opened.transport);
        self.has_abandoned_call = false;
        self.port_name = opened.port_name;
        if !self.known_hello_replies.contains(&opened.hello_reply) {
            if !self.known_hello_replies.is_empty() {
                self.findings.push(BringUpFinding {
                    label: LATER_HELLO_REPLY_LABEL.to_owned(),
                    value: format_hello_reply(opened.hello_reply),
                });
            }
            self.known_hello_replies.push(opened.hello_reply);
        }
    }

    fn close_screen(&mut self) {
        if let Some(transport) = self.screen.take() {
            self.has_abandoned_call |= transport.has_hung_call();
        }
    }

    fn set_finding(&mut self, label: &str, value: impl Into<String>) {
        let value = value.into();
        match self
            .findings
            .iter_mut()
            .find(|finding| finding.label == label)
        {
            Some(finding) => finding.value = value,
            None => self.findings.push(BringUpFinding {
                label: label.to_owned(),
                value,
            }),
        }
    }

    fn tell_start(&mut self) -> Result<(), BringUpTestError> {
        let hello_reply = self.known_hello_replies.first().map_or_else(
            || NO_HELLO_REPLY_VALUE.to_owned(),
            |reply| format_hello_reply(*reply),
        );
        let pixel_write_size = format!("{PIXEL_CHUNK_BYTES} bytes");
        self.conversation.tell(RUN_TITLE)?;
        self.conversation
            .tell(&format!("Screen found on {}.", self.port_name))?;
        self.conversation
            .tell(&format!("{HELLO_REPLY_LABEL}: {hello_reply}"))?;
        self.conversation
            .tell(&format!("{PIXEL_WRITE_SIZE_LABEL}: {pixel_write_size}"))?;
        self.conversation.tell(&format!("\n{INTRO_TEXT}"))?;
        let port_name = self.port_name.clone();
        self.set_finding(PORT_LABEL, port_name);
        self.set_finding(HELLO_REPLY_LABEL, hello_reply);
        self.set_finding(PIXEL_WRITE_SIZE_LABEL, pixel_write_size);
        Ok(())
    }

    fn tell_end(&mut self) -> Result<(), BringUpTestError> {
        let report = format_report(
            &self.findings,
            &self.suspect_rows,
            self.is_every_step_answered,
        );
        self.conversation.tell(&format!("\n{report}"))?;
        self.conversation.tell(&format!("\n{MANUAL_CHECKS_TEXT}"))?;
        Ok(())
    }

    fn run_steps(&mut self) -> Result<(), BringUpTestError> {
        let steps: [fn(&mut Self) -> StepResult; BRING_UP_STEP_COUNT] = [
            |run| run.run_picture_step(1, &RED_STEP, RED_QUESTION, Self::draw_red),
            |run| {
                run.run_picture_step(
                    2,
                    &BLUE_SQUARE_STEP,
                    BLUE_SQUARE_QUESTION,
                    Self::draw_blue_square,
                )
            },
            |run| run.run_picture_step(3, &DARK_STEP, DARK_QUESTION, Self::draw_dark),
            |run| run.run_picture_step(4, &LINES_STEP, LINES_QUESTION, Self::draw_lines),
            |run| {
                run.run_picture_step(
                    5,
                    &BRIGHTNESS_STEP,
                    BRIGHTNESS_QUESTION,
                    Self::draw_brightness,
                )
            },
            Self::run_sleep_step,
            Self::run_write_sizes_step,
            Self::run_cut_off_step,
            Self::run_unplug_step,
        ];
        for step in steps {
            if step(self)? == Flow::Stop {
                break;
            }
        }
        Ok(())
    }

    fn ask_line(&mut self, prompt: &str) -> Result<Option<String>, BringUpTestError> {
        Ok(self.conversation.ask(prompt)?)
    }

    fn ask_step(
        &mut self,
        number: usize,
        step: &BringUpStep,
    ) -> Result<StepAnswer, BringUpTestError> {
        self.step_title = step.title;
        let mut prompt = format!(
            "\n[{number} of {BRING_UP_STEP_COUNT}] {}\n{}\n{}",
            step.title, step.intro, step.enter_hint
        );
        loop {
            let Some(answer) = self.ask_line(&prompt)? else {
                return Ok(StepAnswer::Stop);
            };
            if answer.is_empty() {
                return Ok(StepAnswer::Start);
            }
            if is_key(&answer, SKIP_KEY) {
                return Ok(StepAnswer::Skip);
            }
            if is_key(&answer, STOP_KEY) {
                return Ok(StepAnswer::Stop);
            }
            prompt = step.enter_hint.to_owned();
        }
    }

    fn ask_question(
        &mut self,
        question: BringUpQuestion,
        can_repeat: bool,
    ) -> Result<Answer, BringUpTestError> {
        let hint = if can_repeat {
            ANSWER_OR_REPEAT_HINT
        } else {
            ANSWER_HINT
        };
        let choice_count = question.choices.len();
        let mut lines = vec![format!("\n{}", question.text)];
        lines.extend(
            question
                .choices
                .iter()
                .enumerate()
                .map(|(index, choice)| format!("  {}  {}", index + 1, choice.text)),
        );
        lines.push(hint.to_owned());
        let mut prompt = lines.join("\n");
        loop {
            let Some(answer) = self.ask_line(&prompt)? else {
                return Ok(Answer::Stop);
            };
            if is_key(&answer, STOP_KEY) {
                return Ok(Answer::Stop);
            }
            if can_repeat && is_key(&answer, REPEAT_KEY) {
                return Ok(Answer::Repeat);
            }
            if let Some(choice) = answer
                .parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .and_then(|index| question.choices.get(index))
            {
                return Ok(Answer::Choice(*choice));
            }
            prompt = format!("Please type a number from 1 to {choice_count}. {hint}");
        }
    }

    fn stop(&mut self) -> StepResult {
        let title = self.step_title;
        self.set_finding(STOPPED_LABEL, title);
        self.is_every_step_answered = false;
        Ok(Flow::Stop)
    }

    fn skip(&mut self) -> StepResult {
        let title = self.step_title;
        self.set_finding(title, SKIPPED_VALUE);
        self.is_every_step_answered = false;
        Ok(Flow::Continue)
    }

    /// Tells the rows an answer points to and counts Broken answers in a row; true when the run
    /// has had enough of them.
    fn note_answer(&mut self, choice: BringUpChoice) -> Result<bool, BringUpTestError> {
        let has_rows = matches!(choice.outcome, ChoiceOutcome::Wrong | ChoiceOutcome::Broken)
            && !choice.suspect_rows.is_empty();
        if has_rows {
            let rows: BTreeSet<u8> = choice.suspect_rows.iter().copied().collect();
            self.conversation.tell(&format!(
                "This does not match the protocol table. Rows to suspect: {}",
                format_suspect_rows(&rows)
            ))?;
            self.suspect_rows.extend(rows);
        }
        if choice.outcome == ChoiceOutcome::Broken {
            self.broken_in_a_row += 1;
        } else {
            self.broken_in_a_row = 0;
        }
        Ok(self.broken_in_a_row >= MAX_BROKEN_ANSWERS_IN_A_ROW)
    }

    /// A Broken answer sends the user to replug the Screen.
    fn finish_answer(&mut self, choice: BringUpChoice) -> StepResult {
        if self.note_answer(choice)? {
            return self.stop();
        }
        if choice.outcome == ChoiceOutcome::Broken {
            return self.replug();
        }
        Ok(Flow::Continue)
    }

    fn handle_interrupt(&mut self, label: &str, interrupt: Interrupt) -> StepResult {
        match interrupt {
            Interrupt::Conversation(source) => Err(BringUpTestError::Conversation { source }),
            Interrupt::Screen(error) => {
                self.set_finding(
                    label,
                    format!("connection lost: {}", format_error_chain(&error)),
                );
                self.is_every_step_answered = false;
                self.replug()
            }
        }
    }

    /// Never draws: with a wrong end corner a fill itself breaks the Screen.
    fn replug(&mut self) -> StepResult {
        self.close_screen();
        match self.ask_line(REPLUG_PROMPT)? {
            Some(answer) if !is_key(&answer, STOP_KEY) => self.reconnect(),
            _ => self.stop(),
        }
    }

    /// The old port is closed first, as it is exclusive.
    fn reconnect(&mut self) -> StepResult {
        self.close_screen();
        loop {
            let mut last_error = None;
            for attempt in 0..RECONNECT_ATTEMPTS {
                if attempt > 0 {
                    self.conversation.wait(RECONNECT_INTERVAL);
                }
                match open_screen(self.connect_screen) {
                    Ok(opened) => {
                        self.accept(opened);
                        return Ok(Flow::Continue);
                    }
                    Err(failed) => {
                        self.has_abandoned_call |= failed.has_hung_call;
                        last_error = Some(failed.error);
                    }
                }
            }
            if let Some(error) = last_error {
                self.conversation.tell(&format!(
                    "Could not connect to the Screen: {}",
                    format_error_chain(&error)
                ))?;
                let is_port_busy = matches!(error, ScreenTransportError::PortBusy { .. });
                if is_port_busy && self.has_abandoned_call {
                    self.conversation.tell(PORT_HELD_AFTER_HANG_TEXT)?;
                }
            }
            match self.ask_line(LOOK_AGAIN_PROMPT)? {
                Some(answer) if !is_key(&answer, STOP_KEY) => {}
                _ => return self.stop(),
            }
        }
    }

    /// One attempt, because a failure here is itself the result of the step.
    fn reopen_once(&mut self, label: &str) -> bool {
        self.close_screen();
        match open_screen(self.connect_screen) {
            Ok(opened) => {
                self.accept(opened);
                true
            }
            Err(failed) => {
                self.has_abandoned_call |= failed.has_hung_call;
                let reason = format_error_chain(&failed.error);
                self.set_finding(label, format!("failed: {reason}"));
                false
            }
        }
    }

    fn with_screen<T>(
        &mut self,
        action: impl FnOnce(&mut TimeLimitedTransport) -> Result<T, ScreenDriverError>,
    ) -> Result<T, Interrupt> {
        match self.screen.as_mut() {
            Some(transport) => Ok(action(transport)?),
            None => Err(Interrupt::Screen(ScreenDriverError::Transport(
                ScreenTransportError::Disconnected {
                    port_name: self.port_name.clone(),
                    source: io::Error::from(io::ErrorKind::NotConnected),
                },
            ))),
        }
    }

    fn fill(&mut self, colour: Rgb565) -> Result<(), Interrupt> {
        self.draw_area(FULL_SCREEN, colour)
    }

    fn draw_area(&mut self, dirty_rect: DirtyRect, colour: Rgb565) -> Result<(), Interrupt> {
        let pixels = build_solid_pixels(colour, dirty_rect);
        self.with_screen(|transport| {
            RevisionADriver.draw_dirty_rect(transport, dirty_rect, &pixels)
        })
    }

    fn draw_red(&mut self) -> Result<(), Interrupt> {
        let pixels = build_solid_pixels(RED, FULL_SCREEN);
        let started = Instant::now();
        self.with_screen(|transport| {
            RevisionADriver.draw_dirty_rect(transport, FULL_SCREEN, &pixels)
        })?;
        let elapsed = started.elapsed();
        let value = format!(
            "{} KB/s ({} bytes in {:.2} s, {LINK_SPEED_NOTE})",
            calculate_link_speed(pixels.len(), elapsed),
            pixels.len(),
            elapsed.as_secs_f64()
        );
        self.conversation
            .tell(&format!("{LINK_SPEED_LABEL}: {value}"))?;
        self.set_finding(LINK_SPEED_LABEL, value);
        Ok(())
    }

    fn draw_blue_square(&mut self) -> Result<(), Interrupt> {
        self.draw_area(BLUE_SQUARE, BLUE)
    }

    fn draw_dark(&mut self) -> Result<(), Interrupt> {
        self.conversation.tell(GOING_DARK_TEXT)?;
        self.with_screen(|transport| RevisionADriver.turn_screen_off(transport))?;
        self.conversation.wait(LOOK_TIME);
        self.conversation.tell(COMING_BACK_TEXT)?;
        self.with_screen(|transport| RevisionADriver.turn_screen_on(transport))
    }

    fn draw_lines(&mut self) -> Result<(), Interrupt> {
        let pixels = build_lines_pixels();
        self.with_screen(|transport| RevisionADriver.draw_dirty_rect(transport, LINES_BOX, &pixels))
    }

    fn draw_brightness(&mut self) -> Result<(), Interrupt> {
        self.conversation.tell(BRIGHT_TEXT)?;
        self.set_brightness(BRIGHT_PERCENT)?;
        self.conversation.wait(LOOK_TIME);
        self.conversation.tell(DIM_TEXT)?;
        self.set_brightness(DIM_PERCENT)?;
        self.conversation.wait(LOOK_TIME);
        self.set_brightness(BRING_UP_BRIGHTNESS_PERCENT)
    }

    fn set_brightness(&mut self, percent: u8) -> Result<(), Interrupt> {
        let brightness = build_brightness(percent);
        self.with_screen(|transport| RevisionADriver.set_brightness(transport, brightness))
    }

    fn run_picture_step(
        &mut self,
        number: usize,
        step: &BringUpStep,
        question: BringUpQuestion,
        draw: Draw<'run, 'connect>,
    ) -> StepResult {
        match self.ask_step(number, step)? {
            StepAnswer::Start => {}
            StepAnswer::Skip => return self.skip(),
            StepAnswer::Stop => return self.stop(),
        }
        loop {
            if let Err(interrupt) = draw(self) {
                return self.handle_interrupt(step.title, interrupt);
            }
            match self.ask_question(question, true)? {
                Answer::Choice(choice) => {
                    self.set_finding(step.title, choice.text);
                    return self.finish_answer(choice);
                }
                Answer::Repeat => {}
                Answer::Stop => return self.stop(),
            }
        }
    }

    fn run_sleep_step(&mut self) -> StepResult {
        match self.ask_step(6, &SLEEP_STEP)? {
            StepAnswer::Start => {}
            StepAnswer::Skip => return self.skip(),
            StepAnswer::Stop => return self.stop(),
        }
        let Answer::Choice(choice) = self.ask_question(SLEEP_QUESTION, false)? else {
            return self.stop();
        };
        self.set_finding(SLEEP_STEP.title, choice.text);
        // Nothing is sent before this fill: its result says whether the open port survived.
        match self.fill(BLUE) {
            Ok(()) => self.set_finding(PORT_AFTER_SLEEP_LABEL, PORT_STILL_OPEN_VALUE),
            Err(Interrupt::Conversation(source)) => {
                return Err(BringUpTestError::Conversation { source });
            }
            Err(Interrupt::Screen(error)) => {
                self.set_finding(
                    PORT_AFTER_SLEEP_LABEL,
                    format!("lost: {}", format_error_chain(&error)),
                );
                proceed!(self.reconnect());
                if let Err(interrupt) = self.fill(BLUE) {
                    return self.handle_interrupt(PICTURE_AFTER_SLEEP_LABEL, interrupt);
                }
            }
        }
        match self.ask_question(RECOVERY_QUESTION, false)? {
            Answer::Choice(choice) => {
                self.set_finding(PICTURE_AFTER_SLEEP_LABEL, choice.text);
                self.finish_answer(choice)
            }
            Answer::Repeat | Answer::Stop => self.stop(),
        }
    }

    fn run_write_sizes_step(&mut self) -> StepResult {
        match self.ask_step(7, &WRITE_SIZES_STEP)? {
            StepAnswer::Start => {}
            StepAnswer::Skip => return self.skip(),
            StepAnswer::Stop => return self.stop(),
        }
        for fill in PIXEL_WRITE_SIZE_FILLS {
            self.conversation.tell(&format!(
                "Now all {}, in writes of {} bytes.",
                fill.colour_name, fill.write_bytes
            ))?;
            let label = format!("Write size {}", fill.write_bytes);
            let pixels = build_solid_pixels(fill.colour, FULL_SCREEN);
            let started = Instant::now();
            let sent = self.with_screen(|transport| {
                Ok(send_pixels(
                    transport,
                    FULL_SCREEN,
                    &pixels,
                    fill.write_bytes,
                )?)
            });
            let elapsed = started.elapsed();
            if let Err(interrupt) = sent {
                proceed!(self.handle_interrupt(&label, interrupt));
                continue;
            }
            match self.ask_question(WRITE_SIZE_QUESTION, false)? {
                Answer::Choice(choice) => {
                    let speed = calculate_link_speed(pixels.len(), elapsed);
                    self.set_finding(&label, format!("{}, {speed} KB/s", choice.text));
                    proceed!(self.finish_answer(choice));
                }
                Answer::Repeat | Answer::Stop => return self.stop(),
            }
        }
        Ok(Flow::Continue)
    }

    fn run_cut_off_step(&mut self) -> StepResult {
        match self.ask_step(8, &CUT_OFF_STEP)? {
            StepAnswer::Start => {}
            StepAnswer::Skip => return self.skip(),
            StepAnswer::Stop => return self.stop(),
        }
        let pixels = build_solid_pixels(BLUE, FULL_SCREEN);
        let cut_off = self.with_screen(|transport| {
            Ok(send_pixels(
                transport,
                FULL_SCREEN,
                &pixels[..CUT_OFF_BYTES],
                PIXEL_CHUNK_BYTES,
            )?)
        });
        if let Err(interrupt) = cut_off {
            return self.handle_interrupt(CUT_OFF_STEP.title, interrupt);
        }
        // Closing the port is what leaves the picture unfinished.
        self.close_screen();
        let Answer::Choice(choice) = self.ask_question(CUT_OFF_QUESTION, false)? else {
            return self.stop();
        };
        self.set_finding(CUT_OFF_STEP.title, choice.text);
        self.conversation.tell(REOPEN_TEXT)?;
        if self.reopen_once(PICTURE_WITHOUT_UNPLUGGING_LABEL) {
            match self.fill_and_ask(GREEN, PICTURE_WITHOUT_UNPLUGGING_LABEL)? {
                Recovery::Recovered => return Ok(Flow::Continue),
                Recovery::Stopped => return Ok(Flow::Stop),
                Recovery::NotRecovered => {}
            }
        }
        proceed!(self.replug());
        match self.fill_and_ask(GREEN, PICTURE_AFTER_UNPLUGGING_LABEL)? {
            Recovery::Stopped => Ok(Flow::Stop),
            Recovery::Recovered | Recovery::NotRecovered => Ok(Flow::Continue),
        }
    }

    fn run_unplug_step(&mut self) -> StepResult {
        match self.ask_step(9, &UNPLUG_STEP)? {
            StepAnswer::Start => {}
            StepAnswer::Skip => return self.skip(),
            StepAnswer::Stop => return self.stop(),
        }
        let outcome =
            self.with_screen(|transport| Ok(draw_until_unplugged(transport, UNPLUG_WAIT_LIMIT)));
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(interrupt) => return self.handle_interrupt(UNPLUG_STEP.title, interrupt),
        };
        let UnplugOutcome::Noticed {
            error,
            last_write_time,
        } = outcome
        else {
            let value = format!("not unplugged within {} s", UNPLUG_WAIT_LIMIT.as_secs());
            self.set_finding(UNPLUG_STEP.title, value);
            self.is_every_step_answered = false;
            return Ok(Flow::Continue);
        };
        let value = format!(
            "the write failed after {:.2} s (limit {} s): {}",
            last_write_time.as_secs_f64(),
            SCREEN_WRITE_TIMEOUT.as_secs(),
            format_error_chain(&error)
        );
        self.set_finding(UNPLUG_STEP.title, value);
        self.close_screen();
        match self.ask_line(PLUG_IN_PROMPT)? {
            Some(answer) if !is_key(&answer, STOP_KEY) => {}
            _ => return self.stop(),
        }
        let Answer::Choice(choice) = self.ask_question(POWER_ON_QUESTION, false)? else {
            return self.stop();
        };
        self.set_finding(POWER_ON_LABEL, choice.text);
        if self.note_answer(choice)? {
            return self.stop();
        }
        proceed!(self.reconnect());
        let port_name = self.port_name.clone();
        self.set_finding(PORT_AFTER_REPLUG_LABEL, port_name);
        self.conversation.tell(RED_AFTER_REPLUG_TEXT)?;
        match self.fill_and_ask(RED, PICTURE_AFTER_REPLUG_LABEL)? {
            Recovery::Stopped => Ok(Flow::Stop),
            Recovery::Recovered | Recovery::NotRecovered => Ok(Flow::Continue),
        }
    }

    /// Fills the whole Screen and asks whether it took; never asks for a replug itself.
    fn fill_and_ask(&mut self, colour: Rgb565, label: &str) -> Result<Recovery, BringUpTestError> {
        match self.fill(colour) {
            Ok(()) => {}
            Err(Interrupt::Conversation(source)) => {
                return Err(BringUpTestError::Conversation { source });
            }
            Err(Interrupt::Screen(error)) => {
                self.set_finding(label, format!("failed: {}", format_error_chain(&error)));
                return Ok(Recovery::NotRecovered);
            }
        }
        let Answer::Choice(choice) = self.ask_question(RECOVERY_QUESTION, false)? else {
            self.stop()?;
            return Ok(Recovery::Stopped);
        };
        self.set_finding(label, choice.text);
        if self.note_answer(choice)? {
            self.stop()?;
            return Ok(Recovery::Stopped);
        }
        Ok(if choice.outcome == ChoiceOutcome::Expected {
            Recovery::Recovered
        } else {
            Recovery::NotRecovered
        })
    }
}
