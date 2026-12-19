// Replays whole runs of the Bring-up test on the Simulated screen, answering like a person.
// Also the test of `features/screen/bring_up_test.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tinypane_core::constants::bring_up_test::{
    ANSWER_HINT, BLUE, BLUE_SQUARE_QUESTION, BLUE_SQUARE_STEP, BRIGHTNESS_STEP, COMING_BACK_TEXT,
    CUT_OFF_BYTES, CUT_OFF_QUESTION, CUT_OFF_STEP, DARK_QUESTION, DARK_STEP, GOING_DARK_TEXT,
    GREEN, LINES_QUESTION, LINES_STEP, LINK_SPEED_NOTE, LOOK_AGAIN_PROMPT, LOOK_TIME,
    NO_HELLO_REPLY_VALUE, PIXEL_WRITE_SIZE_FILLS, PORT_HANG_REASON, PORT_HELD_AFTER_HANG_TEXT,
    RECONNECT_ATTEMPTS, RECONNECT_INTERVAL, RECOVERY_QUESTION, RED, RED_QUESTION, RED_STEP,
    REOPEN_TEXT, REPLUG_PROMPT, REPORT_FIRST_LINE, REPORT_LAST_LINE, SKIPPED_VALUE, SLEEP_STEP,
    UNPLUG_STEP, WRITE_SIZE_QUESTION, WRITE_SIZES_STEP,
};
use tinypane_core::constants::frame::FULL_FRAME_BYTES;
use tinypane_core::constants::screen::{COMMAND_PACKET_BYTES, SCREEN_HEIGHT, SCREEN_WIDTH};
use tinypane_core::engine::core_start::format_exit_reason;
use tinypane_core::features::screen::bring_up_test::{
    BringUpTestError, ConnectedScreen, run_bring_up_test,
};
use tinypane_core::features::screen::command_packet::parse_command;
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::simulated_screen::SimulatedScreen;
use tinypane_core::types::bring_up_test::BringUpQuestion;
use tinypane_core::types::frame::Rgb565;

use crate::tools::log_capture::capture_logs;
use crate::tools::scripted_conversation::ScriptedConversation;

const STEP_TITLES: [&str; 9] = [
    "Red picture",
    "Blue square",
    "Dark and back",
    "Straight lines",
    "Brightness",
    "PC sleep",
    "Other write sizes",
    "Picture cut off half-way",
    "Unplug while drawing",
];
const UNPLUG_DELAY: Duration = Duration::from_millis(50);
const SECOND_PORT_NAME: &str = "SIM2";
const NONE_SO_FAR_LINE: &str =
    "Protocol rows to suspect: none so far, but not every step was answered";
const NONE_LINE: &str = "Protocol rows to suspect: none";
const BYTES_PER_PIXEL: usize = 2;

type Reply = Option<Option<String>>;
type Connect<'a> = dyn FnMut() -> Result<ConnectedScreen, ScreenTransportError> + 'a;

// ---------------------------------------------------------------------------------------------
// The Screen, the person and the run

/// The Simulated screen and the name it was last plugged in under.
#[derive(Clone)]
struct Harness {
    screen: SimulatedScreen,
    port_name: Arc<Mutex<String>>,
}

impl Harness {
    fn new() -> Harness {
        Harness {
            screen: SimulatedScreen::new(),
            port_name: Arc::new(Mutex::new("SIM1".to_owned())),
        }
    }

    fn replug(&self, port_name: &str) {
        self.screen.replug(port_name);
        *self.port_name.lock().unwrap() = port_name.to_owned();
    }

    fn connect(&self) -> Result<ConnectedScreen, ScreenTransportError> {
        let transport = self.screen.connect()?;
        Ok(ConnectedScreen {
            port_name: self.port_name.lock().unwrap().clone(),
            transport: Box::new(transport),
        })
    }

    fn run(&self, conversation: &mut ScriptedConversation) -> Result<(), BringUpTestError> {
        run_logged(&mut || self.connect(), conversation)
    }
}

/// Runs inside `capture_logs`: a Screen that stays silent logs an event, and tracing would cache
/// it as off for every other test that can reach it.
fn run_logged(
    connect: &mut Connect<'_>,
    conversation: &mut ScriptedConversation,
) -> Result<(), BringUpTestError> {
    capture_logs(|| run_bring_up_test(connect, conversation)).0
}

fn reply(text: &str) -> Reply {
    Some(Some(text.to_owned()))
}

fn is_step_prompt(prompt: &str) -> bool {
    prompt.contains("s = skip")
}

fn is_question(prompt: &str) -> bool {
    prompt.contains(ANSWER_HINT)
}

/// The number to type for the choice with this text.
fn pick(question: &BringUpQuestion, text: &str) -> String {
    let position = question
        .choices
        .iter()
        .position(|choice| choice.text == text)
        .unwrap_or_else(|| panic!("{:?} has no choice {text:?}", question.text));
    (position + 1).to_string()
}

fn unplug_soon(screen: &SimulatedScreen) {
    let screen = screen.clone();
    thread::spawn(move || {
        thread::sleep(UNPLUG_DELAY);
        screen.unplug();
    });
}

/// What a person does who finds everything right; step 8 is skipped and the cable is pulled in
/// step 9.
fn good_answer(harness: &Harness, title: &str, prompt: &str) -> Option<String> {
    if prompt.contains("Plug the Screen in again") {
        harness.replug(SECOND_PORT_NAME);
        return Some(String::new());
    }
    if is_step_prompt(prompt) {
        if title == CUT_OFF_STEP.title {
            return Some("s".to_owned());
        }
        if title == SLEEP_STEP.title {
            harness.screen.sleep();
            harness.screen.resume();
        }
        if title == UNPLUG_STEP.title {
            unplug_soon(&harness.screen);
        }
        return Some(String::new());
    }
    if is_question(prompt) {
        return Some("1".to_owned());
    }
    Some(String::new())
}

/// `overrides` is asked first; what it leaves open is answered by `good_answer`.
fn conversation(
    harness: &Harness,
    mut overrides: impl FnMut(&str, &str) -> Reply + 'static,
) -> ScriptedConversation {
    let harness = harness.clone();
    ScriptedConversation::new(move |title, prompt| match overrides(title, prompt) {
        Some(answer) => answer,
        None => good_answer(&harness, title, prompt),
    })
}

/// Answers every step prompt with `s` except those of the given titles, which are started; the
/// run stops at the first step that comes after the last one it started, so it never goes on.
fn conversation_for_steps(
    harness: &Harness,
    started_titles: &'static [&'static str],
    mut overrides: impl FnMut(&str, &str) -> Reply + 'static,
) -> ScriptedConversation {
    conversation(harness, move |title, prompt| {
        if let Some(answer) = overrides(title, prompt) {
            return Some(answer);
        }
        if is_step_prompt(prompt) {
            if started_titles.contains(&title) {
                return None;
            }
            return reply("s");
        }
        None
    })
}

// ---------------------------------------------------------------------------------------------
// What the Screen shows

/// What the Screen was showing and holding at one moment.
struct Look {
    picture: Vec<u8>,
    pixel_bytes: usize,
    is_backlight_on: bool,
    brightness_percent: Option<u8>,
    violations: u32,
    is_port_open: bool,
}

impl Look {
    fn of(screen: &SimulatedScreen) -> Look {
        Look {
            picture: screen.picture().bytes().to_vec(),
            pixel_bytes: screen.pixel_bytes_received(),
            is_backlight_on: screen.is_backlight_on(),
            brightness_percent: screen.brightness().map(|brightness| brightness.percent()),
            violations: screen.protocol_violations(),
            is_port_open: screen.is_port_open(),
        }
    }
}

fn is_solid(picture: &[u8], colour: Rgb565) -> bool {
    picture
        .chunks(BYTES_PER_PIXEL)
        .all(|pixel| pixel == colour.to_bytes())
}

fn pixel_at(picture: &[u8], x: usize, y: usize) -> [u8; BYTES_PER_PIXEL] {
    let start = (y * usize::from(SCREEN_WIDTH) + x) * BYTES_PER_PIXEL;
    [picture[start], picture[start + 1]]
}

type SharedLooks = Rc<RefCell<Vec<Look>>>;

/// A recorder for the answer closure of a test: it takes a look when the prompt is asked.
fn take_look(harness: &Harness, looks: &SharedLooks) {
    looks.borrow_mut().push(Look::of(&harness.screen));
}

// ---------------------------------------------------------------------------------------------
// What the report says

fn extract_report(transcript: &str) -> Vec<String> {
    let lines: Vec<&str> = transcript.lines().collect();
    let first = lines
        .iter()
        .position(|line| *line == REPORT_FIRST_LINE)
        .unwrap_or_else(|| panic!("no report in {transcript}"));
    let last = lines
        .iter()
        .rposition(|line| *line == REPORT_LAST_LINE)
        .unwrap_or_else(|| panic!("the report has no end in {transcript}"));
    lines[first..=last]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

fn find_report_value(report: &[String], label: &str) -> Option<String> {
    let start = format!("{label}: ");
    report
        .iter()
        .find_map(|line| line.strip_prefix(&start).map(str::to_owned))
}

fn expect_report_value(report: &[String], label: &str) -> String {
    find_report_value(report, label)
        .unwrap_or_else(|| panic!("no {label:?} line in {}", report.join("\n")))
}

fn run_and_report(harness: &Harness, conversation: &mut ScriptedConversation) -> Vec<String> {
    harness.run(conversation).unwrap();
    extract_report(conversation.transcript())
}

// ---------------------------------------------------------------------------------------------
// Transports that wrap the Simulated screen

/// Never answers a read, like a Screen that does not answer HELLO.
struct SilentReplies {
    inner: Box<dyn ScreenTransport>,
    port_name: String,
}

impl ScreenTransport for SilentReplies {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        self.inner.write_packet(bytes)
    }

    fn read_reply(
        &mut self,
        _buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        Err(ScreenTransportError::TimedOut {
            port_name: self.port_name.clone(),
            timeout,
        })
    }
}

/// Keeps the size of every write, in order.
struct SizeRecorder {
    inner: Box<dyn ScreenTransport>,
    writes: Arc<Mutex<Vec<Vec<u8>>>>,
    is_keeping_bytes: bool,
}

impl ScreenTransport for SizeRecorder {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        let kept = if self.is_keeping_bytes || bytes.len() == COMMAND_PACKET_BYTES {
            bytes.to_vec()
        } else {
            vec![0; bytes.len()]
        };
        self.writes.lock().unwrap().push(kept);
        self.inner.write_packet(bytes)
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.inner.read_reply(buffer, timeout)
    }
}

// ---------------------------------------------------------------------------------------------
// The picture, the dark, the cut-off picture

#[test]
fn the_picture_when_the_blue_square_question_is_asked_is_red_with_a_blue_square_and_nothing_wrong()
{
    let harness = Harness::new();
    let looks: SharedLooks = Rc::default();
    let mut talk = {
        let looks = Rc::clone(&looks);
        let screen = harness.clone();
        conversation(&harness, move |title, prompt| {
            if prompt.contains(BLUE_SQUARE_QUESTION.text) {
                take_look(&screen, &looks);
            }
            (is_step_prompt(prompt) && title == DARK_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    let looks = looks.borrow();
    assert_eq!(looks.len(), 1);
    let look = &looks[0];
    for y in 0..usize::from(SCREEN_HEIGHT) {
        for x in 0..usize::from(SCREEN_WIDTH) {
            let is_inside = (10..42).contains(&x) && (10..42).contains(&y);
            let expected = if is_inside { BLUE } else { RED };
            assert_eq!(
                pixel_at(&look.picture, x, y),
                expected.to_bytes(),
                "{x},{y}"
            );
        }
    }
    assert_eq!(look.brightness_percent, Some(50));
    assert!(look.is_backlight_on);
    assert_eq!(look.violations, 0);
}

#[test]
fn a_good_run_ends_ok_with_no_violation_and_a_line_for_every_step() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, _| None);

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(harness.screen.protocol_violations(), 0);
    for title in STEP_TITLES
        .iter()
        .filter(|title| **title != WRITE_SIZES_STEP.title)
    {
        assert!(
            find_report_value(&report, title).is_some(),
            "no line for {title:?} in {}",
            report.join("\n")
        );
    }
    for fill in PIXEL_WRITE_SIZE_FILLS {
        let label = format!("Write size {}", fill.write_bytes);
        assert!(find_report_value(&report, &label).is_some(), "{label}");
    }
}

#[test]
fn a_good_run_reports_what_each_step_found() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, _| None);

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(expect_report_value(&report, "Red picture"), "All red");
    assert_eq!(
        expect_report_value(&report, "Blue square"),
        "Blue, near the top left corner"
    );
    assert_eq!(
        expect_report_value(&report, "Dark and back"),
        "It went dark, then the same picture came back"
    );
    assert_eq!(
        expect_report_value(&report, "Straight lines"),
        "Straight up and down, green bar at the top"
    );
    assert_eq!(
        expect_report_value(&report, "Brightness"),
        "Bright first, then dim"
    );
    assert_eq!(expect_report_value(&report, "PC sleep"), "It was dark");
    assert_eq!(
        expect_report_value(&report, "Port after sleep"),
        "still open"
    );
    assert_eq!(
        expect_report_value(&report, "Full picture after sleep"),
        "Yes, all of it"
    );
    assert_eq!(
        expect_report_value(&report, CUT_OFF_STEP.title),
        SKIPPED_VALUE
    );
    assert!(expect_report_value(&report, UNPLUG_STEP.title).starts_with("the write failed after "));
    assert_eq!(expect_report_value(&report, "Power-on"), "It was dark");
    assert_eq!(
        expect_report_value(&report, "Port after replug"),
        SECOND_PORT_NAME
    );
    assert_eq!(
        expect_report_value(&report, "Full picture after replug"),
        "Yes, all of it"
    );
    assert!(report.iter().any(
        |line| line == "Protocol rows to suspect: none so far, but not every step was answered"
    ));
}

#[test]
fn a_good_run_starts_its_report_with_the_port_the_hello_reply_and_the_write_size() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, _| None);

    let report = run_and_report(&harness, &mut talk);

    let findings: Vec<&String> = report
        .iter()
        .filter(|line| line.contains(": ") && !line.starts_with("====="))
        .collect();
    assert_eq!(findings[0], "Port: SIM1");
    assert_eq!(findings[1], "HELLO reply: 01 01 01 01 01 01");
    assert_eq!(findings[2], "Pixel write size: 4096 bytes");
}

#[test]
fn a_good_run_writes_only_whole_commands_that_the_bring_up_test_may_send() {
    let harness = Harness::new();
    let writes = Arc::new(Mutex::new(Vec::new()));
    let mut connect = {
        let harness = harness.clone();
        let writes = Arc::clone(&writes);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            let connected = harness.connect()?;
            Ok(ConnectedScreen {
                port_name: connected.port_name,
                transport: Box::new(SizeRecorder {
                    inner: connected.transport,
                    writes: Arc::clone(&writes),
                    is_keeping_bytes: false,
                }),
            })
        }
    };
    let mut talk = conversation(&harness, |_, _| None);

    run_logged(&mut connect, &mut talk).unwrap();

    let writes = writes.lock().unwrap();
    for write in writes
        .iter()
        .filter(|write| write.len() == COMMAND_PACKET_BYTES)
    {
        assert!(parse_command(write).is_ok(), "{write:?}");
    }
    assert_eq!(harness.screen.protocol_violations(), 0);
}

#[test]
fn the_screen_is_prepared_before_the_first_step_and_nothing_is_drawn() {
    let harness = Harness::new();
    let looks: SharedLooks = Rc::default();
    let mut talk = {
        let looks = Rc::clone(&looks);
        let screen = harness.clone();
        conversation(&harness, move |_, prompt| {
            if is_step_prompt(prompt) {
                take_look(&screen, &looks);
                return reply("q");
            }
            None
        })
    };

    harness.run(&mut talk).unwrap();

    let looks = looks.borrow();
    assert_eq!(looks[0].pixel_bytes, 0);
    assert!(looks[0].is_backlight_on);
    assert_eq!(looks[0].brightness_percent, Some(50));
}

#[test]
fn every_step_tells_its_intro_before_it_sends_a_byte() {
    let harness = Harness::new();
    type Key = (usize, bool, Option<u8>);
    fn key_of(screen: &SimulatedScreen) -> Key {
        (
            screen.pixel_bytes_received(),
            screen.is_backlight_on(),
            screen.brightness().map(|brightness| brightness.percent()),
        )
    }
    let last_question: Rc<Cell<Option<Key>>> = Rc::default();
    let intros_seen = Rc::new(Cell::new(0));
    let steps = [
        RED_STEP,
        BLUE_SQUARE_STEP,
        DARK_STEP,
        LINES_STEP,
        BRIGHTNESS_STEP,
        SLEEP_STEP,
        WRITE_SIZES_STEP,
        CUT_OFF_STEP,
        UNPLUG_STEP,
    ];
    // Whatever text carries an intro, nothing was sent since the last question was asked.
    let check_intro: Rc<dyn Fn(&str)> = {
        let screen = harness.screen.clone();
        let last_question = Rc::clone(&last_question);
        let intros_seen = Rc::clone(&intros_seen);
        Rc::new(move |text: &str| {
            let has_intro = steps
                .iter()
                .any(|step| text.contains(step.intro.lines().next().unwrap()));
            if !has_intro {
                return;
            }
            intros_seen.set(intros_seen.get() + 1);
            let key = key_of(&screen);
            match last_question.get() {
                Some(previous) => assert_eq!(key, previous, "sent before the intro: {text}"),
                None => assert_eq!(key.0, 0, "pixels sent before the first intro"),
            }
        })
    };
    let mut talk = {
        let screen = harness.screen.clone();
        let check_intro = Rc::clone(&check_intro);
        conversation(&harness, move |_, prompt| {
            check_intro(prompt);
            if is_question(prompt) {
                last_question.set(Some(key_of(&screen)));
            }
            None
        })
    }
    .on_tell(move |text| check_intro(text));

    harness.run(&mut talk).unwrap();

    assert_eq!(intros_seen.get(), 9);
}

#[test]
fn dark_and_back_tells_before_each_command_and_the_backlight_follows() {
    let harness = Harness::new();
    let events: Rc<RefCell<Vec<(&'static str, bool)>>> = Rc::default();
    let waits: Rc<RefCell<Vec<(bool, Duration)>>> = Rc::default();
    let before_step: SharedLooks = Rc::default();
    let at_question: SharedLooks = Rc::default();
    let mut talk = {
        let screen = harness.clone();
        let before_step = Rc::clone(&before_step);
        let at_question = Rc::clone(&at_question);
        conversation(&harness, move |title, prompt| {
            if is_step_prompt(prompt) && title == DARK_STEP.title {
                take_look(&screen, &before_step);
            }
            if prompt.contains(DARK_QUESTION.text) {
                take_look(&screen, &at_question);
            }
            (is_step_prompt(prompt) && title == LINES_STEP.title).then(|| Some("q".to_owned()))
        })
    }
    .on_tell({
        let screen = harness.screen.clone();
        let events = Rc::clone(&events);
        move |text| {
            if text.contains(GOING_DARK_TEXT) {
                events
                    .borrow_mut()
                    .push(("goes dark", screen.is_backlight_on()));
            }
            if text.contains(COMING_BACK_TEXT) {
                events
                    .borrow_mut()
                    .push(("comes back", screen.is_backlight_on()));
            }
        }
    })
    .on_wait({
        let screen = harness.screen.clone();
        let waits = Rc::clone(&waits);
        move |told, duration| {
            if told.contains(GOING_DARK_TEXT) {
                waits
                    .borrow_mut()
                    .push((screen.is_backlight_on(), duration));
            }
        }
    });

    harness.run(&mut talk).unwrap();

    assert_eq!(
        *events.borrow(),
        [("goes dark", true), ("comes back", false)]
    );
    assert_eq!(*waits.borrow(), [(false, LOOK_TIME)]);
    let (before, after) = (before_step.borrow(), at_question.borrow());
    assert!(after[0].is_backlight_on);
    assert!(after[0].picture == before[0].picture, "the picture changed");
}

#[test]
fn a_cut_off_picture_leaves_the_upper_half_blue_and_the_port_closed() {
    let harness = Harness::new();
    let before_step: SharedLooks = Rc::default();
    let at_question: SharedLooks = Rc::default();
    let recoveries: SharedLooks = Rc::default();
    let mut talk = {
        let screen = harness.clone();
        let (before_step, at_question, recoveries) = (
            Rc::clone(&before_step),
            Rc::clone(&at_question),
            Rc::clone(&recoveries),
        );
        conversation_for_steps(&harness, &[CUT_OFF_STEP.title], move |title, prompt| {
            if is_step_prompt(prompt) && title == CUT_OFF_STEP.title {
                take_look(&screen, &before_step);
                return reply("");
            }
            if prompt.contains(CUT_OFF_QUESTION.text) {
                take_look(&screen, &at_question);
            }
            if prompt.contains(RECOVERY_QUESTION.text) {
                take_look(&screen, &recoveries);
                // The first picture without a replug fails; the one after it works.
                let is_first = recoveries.borrow().len() == 1;
                return reply(if is_first { "2" } else { "1" });
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == UNPLUG_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    let report = run_and_report(&harness, &mut talk);

    let (before, cut) = (before_step.borrow(), at_question.borrow());
    assert!(is_solid(&cut[0].picture[..CUT_OFF_BYTES], BLUE));
    assert!(cut[0].picture[CUT_OFF_BYTES..] == before[0].picture[CUT_OFF_BYTES..]);
    assert!(!cut[0].is_port_open);
    let recoveries = recoveries.borrow();
    assert_eq!(recoveries.len(), 2);
    assert!(!is_solid(&recoveries[0].picture, GREEN));
    assert!(is_solid(&recoveries[1].picture, GREEN));
    let transcript = talk.transcript();
    assert!(transcript.contains(REOPEN_TEXT.lines().next().unwrap()));
    assert_eq!(
        expect_report_value(&report, "Full picture without unplugging"),
        "No"
    );
    assert_eq!(
        expect_report_value(&report, "Full picture after unplugging"),
        "Yes, all of it"
    );
}

// ---------------------------------------------------------------------------------------------
// The lines the run tells

#[test]
fn the_port_the_hello_reply_the_write_size_and_the_link_speed_are_told_and_reported() {
    let harness = Harness::new();
    let mut talk = conversation_for_steps(&harness, &[RED_STEP.title], |title, prompt| {
        (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title).then(|| Some("q".to_owned()))
    });

    let report = run_and_report(&harness, &mut talk);

    let transcript = talk.transcript();
    assert!(transcript.contains("Screen found on SIM1."));
    assert!(transcript.contains("HELLO reply: 01 01 01 01 01 01"));
    assert!(transcript.contains("Pixel write size: 4096 bytes"));
    assert!(transcript.contains(" KB/s"));
    assert!(find_report_value(&report, "Port").as_deref() == Some("SIM1"));
    assert!(find_report_value(&report, "HELLO reply").as_deref() == Some("01 01 01 01 01 01"));
    assert!(find_report_value(&report, "Pixel write size").as_deref() == Some("4096 bytes"));
    let speed = expect_report_value(&report, "Link speed");
    assert!(speed.contains(" KB/s (307200 bytes in "), "{speed}");
    let note_end = format!(", {LINK_SPEED_NOTE})");
    assert!(speed.ends_with(&note_end), "{speed}");
    let speed_lines: Vec<&str> = transcript
        .lines()
        .filter(|line| line.contains(" KB/s (307200 bytes in "))
        .collect();
    assert!(speed_lines.len() >= 2, "told and reported: {speed_lines:?}");
    assert!(
        speed_lines.iter().all(|line| line.ends_with(&note_end)),
        "{speed_lines:?}"
    );
}

#[test]
fn a_screen_that_does_not_answer_hello_is_said_so_and_the_run_goes_on() {
    let harness = Harness::new();
    let mut connect = {
        let harness = harness.clone();
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            let connected = harness.connect()?;
            Ok(ConnectedScreen {
                transport: Box::new(SilentReplies {
                    inner: connected.transport,
                    port_name: connected.port_name.clone(),
                }),
                port_name: connected.port_name,
            })
        }
    };
    let mut talk = conversation_for_steps(&harness, &[RED_STEP.title], |title, prompt| {
        (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title).then(|| Some("q".to_owned()))
    });

    run_logged(&mut connect, &mut talk).unwrap();

    let report = extract_report(talk.transcript());
    assert!(
        talk.transcript()
            .contains(&format!("HELLO reply: {NO_HELLO_REPLY_VALUE}"))
    );
    assert_eq!(
        find_report_value(&report, "HELLO reply").as_deref(),
        Some(NO_HELLO_REPLY_VALUE)
    );
    assert!(talk.transcript().contains(BLUE_SQUARE_STEP.title));
}

#[test]
fn a_hello_reply_that_comes_after_a_replug_is_reported_as_a_later_one() {
    let harness = Harness::new();
    let connects = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let connects = Rc::clone(&connects);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            connects.set(connects.get() + 1);
            let connected = harness.connect()?;
            if connects.get() > 1 {
                return Ok(connected);
            }
            Ok(ConnectedScreen {
                transport: Box::new(SilentReplies {
                    inner: connected.transport,
                    port_name: connected.port_name.clone(),
                }),
                port_name: connected.port_name,
            })
        }
    };
    let mut talk = {
        let screen = harness.clone();
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let report = extract_report(talk.transcript());
    assert_eq!(
        find_report_value(&report, "HELLO reply").as_deref(),
        Some(NO_HELLO_REPLY_VALUE)
    );
    assert_eq!(
        find_report_value(&report, "HELLO reply on a later connect").as_deref(),
        Some("01 01 01 01 01 01")
    );
}

#[test]
fn a_hello_reply_that_stays_the_same_after_a_replug_adds_no_line() {
    let harness = Harness::new();
    let mut talk = {
        let screen = harness.clone();
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(
        find_report_value(&report, "HELLO reply on a later connect"),
        None
    );
}

// ---------------------------------------------------------------------------------------------
// Other write sizes

#[test]
fn other_write_sizes_send_the_fills_in_writes_of_64_16384_and_the_whole_picture() {
    let harness = Harness::new();
    let writes: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let mut connect = {
        let harness = harness.clone();
        let writes = Arc::clone(&writes);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            let connected = harness.connect()?;
            Ok(ConnectedScreen {
                port_name: connected.port_name,
                transport: Box::new(SizeRecorder {
                    inner: connected.transport,
                    writes: Arc::clone(&writes),
                    is_keeping_bytes: false,
                }),
            })
        }
    };
    let looks: SharedLooks = Rc::default();
    let mut talk = {
        let screen = harness.clone();
        let looks = Rc::clone(&looks);
        conversation_for_steps(&harness, &[WRITE_SIZES_STEP.title], move |title, prompt| {
            if prompt.contains(WRITE_SIZE_QUESTION.text) {
                take_look(&screen, &looks);
            }
            (is_step_prompt(prompt) && title == CUT_OFF_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let writes = writes.lock().unwrap();
    let fills: Vec<&[Vec<u8>]> = writes
        .split(|write| write.len() == COMMAND_PACKET_BYTES)
        .filter(|group| !group.is_empty())
        .collect();
    assert_eq!(fills.len(), 3);
    for (fill, expected) in fills.iter().zip(PIXEL_WRITE_SIZE_FILLS) {
        let (last, others) = fill.split_last().unwrap();
        assert!(
            others
                .iter()
                .all(|write| write.len() == expected.write_bytes)
        );
        assert!(!last.is_empty() && last.len() <= expected.write_bytes);
        let total: usize = fill.iter().map(Vec::len).sum();
        assert_eq!(total, FULL_FRAME_BYTES);
    }
    let looks = looks.borrow();
    assert_eq!(looks.len(), 3);
    for (look, expected) in looks.iter().zip(PIXEL_WRITE_SIZE_FILLS) {
        assert!(
            is_solid(&look.picture, expected.colour),
            "{}",
            expected.colour_name
        );
        assert_eq!(look.violations, 0);
    }
}

#[test]
fn a_wrong_write_size_answer_is_reported_and_names_the_write_size_row() {
    let harness = Harness::new();
    let mut talk = conversation_for_steps(&harness, &[WRITE_SIZES_STEP.title], |title, prompt| {
        if prompt.contains(WRITE_SIZE_QUESTION.text) {
            return reply(&pick(
                &WRITE_SIZE_QUESTION,
                "No, or it has spots or stripes",
            ));
        }
        if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
            return reply("q");
        }
        (is_step_prompt(prompt) && title == CUT_OFF_STEP.title).then(|| Some("q".to_owned()))
    });

    let report = run_and_report(&harness, &mut talk);

    assert!(
        report
            .iter()
            .any(|line| line == "Protocol rows to suspect: 16 (pixel write size)")
    );
}

// ---------------------------------------------------------------------------------------------
// Errors before the first line

fn build_busy_or_missing_run(prepare: impl FnOnce(&Harness)) -> (BringUpTestError, String) {
    let harness = Harness::new();
    prepare(&harness);
    let mut talk = ScriptedConversation::new(|_, prompt| panic!("asked {prompt:?}"));

    let error = harness.run(&mut talk).unwrap_err();

    (error, talk.transcript().to_owned())
}

#[test]
fn an_unplugged_screen_is_no_screen_and_nothing_is_told() {
    let (error, transcript) = build_busy_or_missing_run(|harness| harness.screen.unplug());

    assert!(
        matches!(error, BringUpTestError::NoScreen { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "no Screen was found; plug it into this PC, wait 5 seconds and run this command again"
    );
    assert_eq!(transcript, "");
}

#[test]
fn a_busy_port_is_port_busy_with_the_port_in_its_one_line_and_nothing_is_told() {
    let (error, transcript) =
        build_busy_or_missing_run(|harness| harness.screen.set_port_busy(true));

    assert!(
        matches!(error, BringUpTestError::PortBusy { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "another program is using the Screen; close it (the TURMO app, also its icon next to the clock) and run this command again"
    );
    let reason = format_exit_reason(&error);
    assert!(!reason.contains('\n') && !reason.contains('\r'), "{reason}");
    assert!(reason.contains("SIM1"), "{reason}");
    assert_eq!(transcript, "");
}

#[test]
fn any_other_open_error_is_cannot_open_and_nothing_is_told() {
    let harness = Harness::new();
    let mut connect = || -> Result<ConnectedScreen, ScreenTransportError> {
        Err(ScreenTransportError::Disconnected {
            port_name: "SIM1".to_owned(),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        })
    };
    let mut talk = ScriptedConversation::new(|_, prompt| panic!("asked {prompt:?}"));

    let error = run_logged(&mut connect, &mut talk).unwrap_err();

    assert!(
        matches!(error, BringUpTestError::CannotOpen { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "the Screen was found but could not be opened; unplug it, plug it in again and run this command again"
    );
    assert_eq!(talk.transcript(), "");
    drop(harness);
}

// ---------------------------------------------------------------------------------------------
// Wrong and broken answers

fn answer_lines_slanted() -> impl FnMut(&str, &str) -> Reply + 'static {
    |title, prompt| {
        if prompt.contains(LINES_QUESTION.text) {
            return reply(&pick(&LINES_QUESTION, "Slanted"));
        }
        (is_step_prompt(prompt) && title == BRIGHTNESS_STEP.title).then(|| Some("q".to_owned()))
    }
}

#[test]
fn a_slanted_answer_tells_the_end_corner_row_and_asks_for_no_replug() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, answer_lines_slanted());

    let report = run_and_report(&harness, &mut talk);

    let transcript = talk.transcript();
    assert!(
        transcript
            .contains("This does not match the protocol table. Rows to suspect: 10 (end corner)"),
        "{transcript}"
    );
    assert!(!transcript.contains("Unplug the Screen, wait 3 seconds"));
    assert!(
        report
            .iter()
            .any(|line| line == "Protocol rows to suspect: 10 (end corner)")
    );
}

#[test]
fn two_wrong_answers_give_both_rows_in_the_report_in_row_order() {
    let harness = Harness::new();
    let mut slanted = answer_lines_slanted();
    let mut talk = conversation(&harness, move |title, prompt| {
        if prompt.contains(RED_QUESTION.text) {
            return reply(&pick(&RED_QUESTION, "All blue"));
        }
        slanted(title, prompt)
    });

    let report = run_and_report(&harness, &mut talk);

    assert!(report.iter().any(|line| {
        line == "Protocol rows to suspect: 10 (end corner), 11 (colour and byte order)"
    }));
}

#[test]
fn a_right_answer_names_no_row_and_tells_nothing_about_the_table() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |title, prompt| {
        (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title).then(|| Some("q".to_owned()))
    });

    harness.run(&mut talk).unwrap();

    assert!(!talk.transcript().contains("Rows to suspect"));
}

#[test]
fn a_broken_answer_asks_for_a_replug_connects_again_and_draws_no_fill() {
    let harness = Harness::new();
    let connects = Rc::new(Cell::new(0));
    let at_replug: SharedLooks = Rc::default();
    let at_next_step: SharedLooks = Rc::default();
    let mut connect = {
        let harness = harness.clone();
        let connects = Rc::clone(&connects);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            connects.set(connects.get() + 1);
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let (at_replug, at_next_step) = (Rc::clone(&at_replug), Rc::clone(&at_next_step));
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                take_look(&screen, &at_replug);
                screen.replug("SIM1");
                return reply("");
            }
            if is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title {
                take_look(&screen, &at_next_step);
                return reply("q");
            }
            None
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    assert_eq!(connects.get(), 2);
    let (at_replug, at_next_step) = (at_replug.borrow(), at_next_step.borrow());
    assert_eq!(at_replug.len(), 1);
    assert_eq!(at_next_step[0].pixel_bytes, at_replug[0].pixel_bytes);
    assert!(at_next_step[0].is_backlight_on);
    assert_eq!(at_next_step[0].brightness_percent, Some(50));
}

fn broken_answer(prompt: &str) -> Option<String> {
    [
        (&RED_QUESTION, "Nothing changed, or it is dark"),
        (&BLUE_SQUARE_QUESTION, "No square, or the picture is broken"),
        (&DARK_QUESTION, "It went dark and stayed dark"),
        (&LINES_QUESTION, "No box, or the picture is broken"),
    ]
    .iter()
    .find(|(question, _)| prompt.contains(question.text))
    .map(|(question, text)| pick(question, text))
}

#[test]
fn four_broken_answers_in_a_row_end_the_run_with_a_report() {
    let harness = Harness::new();
    let mut talk = {
        let screen = harness.clone();
        conversation(&harness, move |_, prompt| {
            if let Some(number) = broken_answer(prompt) {
                return reply(&number);
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            None
        })
    };

    let report = run_and_report(&harness, &mut talk);

    assert!(!talk.transcript().contains(BRIGHTNESS_STEP.intro));
    assert!(
        report
            .iter()
            .any(|line| line.starts_with("Straight lines: "))
    );
}

#[test]
fn three_broken_answers_and_then_a_right_one_do_not_end_the_run() {
    let harness = Harness::new();
    let mut talk = {
        let screen = harness.clone();
        conversation(&harness, move |title, prompt| {
            if prompt.contains(LINES_QUESTION.text) {
                return reply("1");
            }
            if let Some(number) = broken_answer(prompt) {
                return reply(&number);
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == BRIGHTNESS_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    assert!(talk.transcript().contains(BRIGHTNESS_STEP.intro));
}

#[test]
fn a_right_answer_in_between_resets_the_count_of_broken_answers() {
    let harness = Harness::new();
    let mut talk = {
        let screen = harness.clone();
        conversation(&harness, move |title, prompt| {
            if prompt.contains(DARK_QUESTION.text) {
                return reply("1");
            }
            if let Some(number) = broken_answer(prompt) {
                return reply(&number);
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == BRIGHTNESS_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    assert!(talk.transcript().contains(BRIGHTNESS_STEP.intro));
}

#[test]
fn a_connection_lost_in_step_two_is_a_finding_with_the_reason_and_leads_to_the_replug() {
    let harness = Harness::new();
    let replug_asked = Rc::new(Cell::new(0));
    let mut talk = {
        let screen = harness.clone();
        let replug_asked = Rc::clone(&replug_asked);
        conversation(&harness, move |title, prompt| {
            if is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title {
                screen.screen.unplug();
                return reply("");
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                replug_asked.set(replug_asked.get() + 1);
                screen.replug("SIM1");
                return reply("");
            }
            (is_step_prompt(prompt) && title == DARK_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    let report = run_and_report(&harness, &mut talk);

    let value = expect_report_value(&report, "Blue square");
    assert!(value.starts_with("connection lost: "), "{value}");
    assert!(value.len() > "connection lost: ".len());
    assert!(report.iter().any(|line| line == NONE_SO_FAR_LINE));
    assert_eq!(replug_asked.get(), 1);
}

// ---------------------------------------------------------------------------------------------
// PC sleep

#[test]
fn a_port_that_survives_the_sleep_is_still_open_and_the_fill_follows() {
    let harness = Harness::new();
    let at_recovery: SharedLooks = Rc::default();
    let connects = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let connects = Rc::clone(&connects);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            connects.set(connects.get() + 1);
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let at_recovery = Rc::clone(&at_recovery);
        conversation_for_steps(&harness, &[SLEEP_STEP.title], move |title, prompt| {
            if is_step_prompt(prompt) && title == SLEEP_STEP.title {
                screen.screen.sleep();
                screen.screen.resume();
                return reply("");
            }
            if prompt.contains(RECOVERY_QUESTION.text) {
                take_look(&screen, &at_recovery);
            }
            (is_step_prompt(prompt) && title == WRITE_SIZES_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let report = extract_report(talk.transcript());
    assert_eq!(
        expect_report_value(&report, "Port after sleep"),
        "still open"
    );
    assert_eq!(connects.get(), 1);
    assert!(is_solid(&at_recovery.borrow()[0].picture, BLUE));
}

#[test]
fn a_port_lost_in_the_sleep_is_reported_and_the_fill_arrives_after_a_reconnect() {
    let harness = Harness::new();
    let at_recovery: SharedLooks = Rc::default();
    let connects = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let connects = Rc::clone(&connects);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            connects.set(connects.get() + 1);
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let at_recovery = Rc::clone(&at_recovery);
        conversation_for_steps(&harness, &[SLEEP_STEP.title], move |title, prompt| {
            if is_step_prompt(prompt) && title == SLEEP_STEP.title {
                screen.replug(SECOND_PORT_NAME);
                return reply("");
            }
            if prompt.contains(RECOVERY_QUESTION.text) {
                take_look(&screen, &at_recovery);
            }
            (is_step_prompt(prompt) && title == WRITE_SIZES_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let report = extract_report(talk.transcript());
    let port = expect_report_value(&report, "Port after sleep");
    assert!(port.starts_with("lost: "), "{port}");
    assert_eq!(connects.get(), 2);
    assert!(is_solid(&at_recovery.borrow()[0].picture, BLUE));
    assert_eq!(at_recovery.borrow()[0].violations, 0);
}

// ---------------------------------------------------------------------------------------------
// Finding the Screen again

#[test]
fn a_screen_found_only_at_the_fifth_attempt_connects_and_the_run_goes_on() {
    let harness = Harness::new();
    let is_replugging = Rc::new(Cell::new(false));
    let failures = Rc::new(Cell::new(0));
    let waits = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        let failures = Rc::clone(&failures);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            if is_replugging.get() && failures.get() < 4 {
                failures.set(failures.get() + 1);
                return Err(ScreenTransportError::NotFound {
                    vendor_id: 0x1A86,
                    product_id: 0x5722,
                });
            }
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                is_replugging.set(true);
                return reply("");
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    }
    .on_wait({
        let waits = Rc::clone(&waits);
        move |_, duration| {
            if duration == RECONNECT_INTERVAL {
                waits.set(waits.get() + 1);
            }
        }
    });

    run_logged(&mut connect, &mut talk).unwrap();

    assert_eq!(failures.get(), 4);
    assert_eq!(waits.get(), 4);
    assert!(talk.transcript().contains(BLUE_SQUARE_STEP.title));
    assert!(!talk.transcript().contains(LOOK_AGAIN_PROMPT));
}

#[test]
fn a_screen_that_never_shows_up_asks_to_look_again_and_q_still_gives_a_report() {
    let harness = Harness::new();
    let is_replugging = Rc::new(Cell::new(false));
    let attempts = Rc::new(Cell::new(0));
    let waits = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        let attempts = Rc::clone(&attempts);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            if is_replugging.get() {
                attempts.set(attempts.get() + 1);
                return Err(ScreenTransportError::NotFound {
                    vendor_id: 0x1A86,
                    product_id: 0x5722,
                });
            }
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        conversation_for_steps(&harness, &[RED_STEP.title], move |_, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                is_replugging.set(true);
                return reply("");
            }
            prompt
                .contains(LOOK_AGAIN_PROMPT)
                .then(|| Some("q".to_owned()))
        })
    }
    .on_wait({
        let waits = Rc::clone(&waits);
        move |_, duration| {
            if duration == RECONNECT_INTERVAL {
                waits.set(waits.get() + 1);
            }
        }
    });

    let report = run_and_report_with(&mut connect, &mut talk);

    assert_eq!(attempts.get(), RECONNECT_ATTEMPTS as usize);
    assert!((19..=20).contains(&waits.get()), "{}", waits.get());
    assert_eq!(expect_report_value(&report, "Stopped at"), RED_STEP.title);
}

fn run_and_report_with(connect: &mut Connect<'_>, talk: &mut ScriptedConversation) -> Vec<String> {
    run_logged(connect, talk).unwrap();
    extract_report(talk.transcript())
}

#[test]
fn a_screen_that_shows_up_after_the_look_again_prompt_goes_on_with_the_next_step() {
    let harness = Harness::new();
    let is_replugging = Rc::new(Cell::new(false));
    let attempts = Rc::new(Cell::new(0));
    let mut connect = {
        let harness = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        let attempts = Rc::clone(&attempts);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            if is_replugging.get() {
                attempts.set(attempts.get() + 1);
                if attempts.get() <= RECONNECT_ATTEMPTS as usize {
                    return Err(ScreenTransportError::NotFound {
                        vendor_id: 0x1A86,
                        product_id: 0x5722,
                    });
                }
            }
            harness.connect()
        }
    };
    let mut talk = {
        let screen = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                is_replugging.set(true);
                return reply("");
            }
            if prompt.contains(LOOK_AGAIN_PROMPT) {
                return reply("");
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    assert!(talk.transcript().contains(LOOK_AGAIN_PROMPT));
    assert!(talk.transcript().contains(BLUE_SQUARE_STEP.intro));
}

// ---------------------------------------------------------------------------------------------
// Skip, stop and wrong input

#[test]
fn skipping_every_step_sends_no_picture_and_reports_every_step_as_skipped() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, prompt| {
        is_step_prompt(prompt).then(|| reply("s")).flatten()
    });

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(harness.screen.pixel_bytes_received(), 0);
    assert_eq!(harness.screen.protocol_violations(), 0);
    for title in STEP_TITLES {
        assert_eq!(
            expect_report_value(&report, title),
            SKIPPED_VALUE,
            "{title}"
        );
    }
}

#[test]
fn a_capital_s_skips_a_step_like_a_small_one() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, prompt| {
        is_step_prompt(prompt).then(|| reply("S")).flatten()
    });

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(expect_report_value(&report, "Red picture"), SKIPPED_VALUE);
    assert_eq!(harness.screen.pixel_bytes_received(), 0);
}

/// Where a run is stopped.
#[derive(Clone, Copy, Debug)]
enum StopAt {
    StepPrompt,
    Question,
    ReplugPrompt,
    LookAgainPrompt,
    PlugInPrompt,
}

fn run_stopped_at(place: StopAt, answer: Option<&str>) -> (Vec<String>, &'static str) {
    let harness = Harness::new();
    let is_replugging = Rc::new(Cell::new(false));
    let mut connect = {
        let harness = harness.clone();
        let is_replugging = Rc::clone(&is_replugging);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            if is_replugging.get() {
                return Err(ScreenTransportError::NotFound {
                    vendor_id: 0x1A86,
                    product_id: 0x5722,
                });
            }
            harness.connect()
        }
    };
    let answer = answer.map(str::to_owned);
    let mut talk = {
        let screen = harness.clone();
        conversation(&harness, move |title, prompt| {
            let stop = || Some(answer.clone());
            let is_plug_in = prompt.contains("Plug the Screen in again");
            match place {
                StopAt::StepPrompt if is_step_prompt(prompt) => return stop(),
                StopAt::Question if is_question(prompt) => return stop(),
                StopAt::ReplugPrompt if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) => {
                    return stop();
                }
                StopAt::LookAgainPrompt if prompt.contains(LOOK_AGAIN_PROMPT) => return stop(),
                StopAt::PlugInPrompt if is_plug_in => return stop(),
                _ => {}
            }
            if matches!(place, StopAt::ReplugPrompt | StopAt::LookAgainPrompt)
                && prompt.contains(RED_QUESTION.text)
            {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if matches!(place, StopAt::LookAgainPrompt)
                && prompt.contains(REPLUG_PROMPT.lines().next().unwrap())
            {
                screen.replug("SIM1");
                is_replugging.set(true);
                return reply("");
            }
            if matches!(place, StopAt::PlugInPrompt) && is_step_prompt(prompt) {
                if title == UNPLUG_STEP.title {
                    unplug_soon(&screen.screen);
                    return reply("");
                }
                return reply("s");
            }
            None
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let stopped_in = match place {
        StopAt::PlugInPrompt => UNPLUG_STEP.title,
        _ => RED_STEP.title,
    };
    (extract_report(talk.transcript()), stopped_in)
}

fn assert_stops_at(place: StopAt) {
    for answer in [Some("q"), Some("Q"), None] {
        let (report, title) = run_stopped_at(place, answer);

        assert_eq!(
            find_report_value(&report, "Stopped at").as_deref(),
            Some(title),
            "{place:?} {answer:?}"
        );
    }
}

#[test]
fn q_or_a_closed_input_at_a_step_prompt_ends_with_a_report_that_says_where() {
    assert_stops_at(StopAt::StepPrompt);
}

#[test]
fn q_or_a_closed_input_at_a_question_ends_with_a_report_that_says_where() {
    assert_stops_at(StopAt::Question);
}

#[test]
fn q_or_a_closed_input_at_the_replug_prompt_ends_with_a_report_that_says_where() {
    assert_stops_at(StopAt::ReplugPrompt);
}

#[test]
fn q_or_a_closed_input_at_the_look_again_prompt_ends_with_a_report_that_says_where() {
    assert_stops_at(StopAt::LookAgainPrompt);
}

#[test]
fn q_or_a_closed_input_at_the_plug_in_prompt_ends_with_a_report_that_says_where() {
    assert_stops_at(StopAt::PlugInPrompt);
}

#[test]
fn a_run_that_ends_normally_has_no_stopped_at_line() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, _| None);

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(find_report_value(&report, "Stopped at"), None);
}

#[test]
fn r_draws_the_picture_again_and_asks_the_same_question_again() {
    let harness = Harness::new();
    let looks: SharedLooks = Rc::default();
    let mut talk = {
        let screen = harness.clone();
        let looks = Rc::clone(&looks);
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                take_look(&screen, &looks);
                return reply(if looks.borrow().len() == 1 { "r" } else { "1" });
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    let looks = looks.borrow();
    assert_eq!(looks.len(), 2);
    assert_eq!(looks[0].pixel_bytes, FULL_FRAME_BYTES);
    assert_eq!(looks[1].pixel_bytes, 2 * FULL_FRAME_BYTES);
    assert!(is_solid(&looks[1].picture, RED));
}

#[test]
fn an_answer_that_is_not_a_choice_asks_again_and_draws_nothing_more() {
    let harness = Harness::new();
    let looks: SharedLooks = Rc::default();
    let invalid = ["7", "abc", "", "0", "6", "-1", "1 2"];
    // Every ask from the question on is answered from the list, whatever the prompt says.
    let answered = Rc::new(Cell::new(0));
    let mut talk = {
        let screen = harness.clone();
        let looks = Rc::clone(&looks);
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            let is_first = prompt.contains(RED_QUESTION.text) && answered.get() == 0;
            if is_first || (answered.get() > 0 && answered.get() <= invalid.len()) {
                take_look(&screen, &looks);
                let answer = invalid.get(answered.get()).copied().unwrap_or("1");
                answered.set(answered.get() + 1);
                return reply(answer);
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    let looks = looks.borrow();
    assert_eq!(looks.len(), invalid.len() + 1);
    assert!(
        looks
            .iter()
            .all(|look| look.pixel_bytes == FULL_FRAME_BYTES)
    );
    assert_eq!(harness.screen.pixel_bytes_received(), FULL_FRAME_BYTES);
}

#[test]
fn an_answer_that_is_not_enter_s_or_q_at_a_step_prompt_asks_again_and_starts_nothing() {
    let harness = Harness::new();
    let asks = Rc::new(Cell::new(0));
    let first_picture_bytes = Rc::new(Cell::new(usize::MAX));
    let mut talk = {
        let asks = Rc::clone(&asks);
        let first_picture_bytes = Rc::clone(&first_picture_bytes);
        let screen = harness.clone();
        conversation(&harness, move |title, prompt| {
            if is_step_prompt(prompt) && title == RED_STEP.title {
                asks.set(asks.get() + 1);
                if asks.get() == 1 {
                    return reply("go");
                }
                if asks.get() == 2 {
                    first_picture_bytes.set(screen.screen.pixel_bytes_received());
                    return reply("");
                }
            }
            (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title)
                .then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    assert_eq!(asks.get(), 2);
    assert_eq!(first_picture_bytes.get(), 0);
}

#[test]
fn the_question_is_asked_with_every_choice_numbered() {
    let harness = Harness::new();
    let mut talk = conversation_for_steps(&harness, &[RED_STEP.title], |title, prompt| {
        (is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title).then(|| Some("q".to_owned()))
    });

    harness.run(&mut talk).unwrap();

    let transcript = talk.transcript();
    assert!(transcript.contains(RED_QUESTION.text));
    for (index, choice) in RED_QUESTION.choices.iter().enumerate() {
        assert!(
            transcript.lines().any(|line| {
                let line = line.trim_start();
                line.starts_with(&format!("{} ", index + 1)) && line.ends_with(choice.text)
            }),
            "no numbered line for {:?}",
            choice.text
        );
    }
    assert!(transcript.contains(ANSWER_HINT));
}

// ---------------------------------------------------------------------------------------------
// The report says "none" only when every step was answered

/// Every step is answered; step 8 recovers the way the cut-off test does.
fn run_all_nine_steps(is_port_lost_in_sleep: bool) -> Vec<String> {
    let harness = Harness::new();
    let is_in_cut_off_step = Rc::new(Cell::new(false));
    let recoveries_in_step = Rc::new(Cell::new(0));
    let mut talk = {
        let screen = harness.clone();
        let is_in_cut_off_step = Rc::clone(&is_in_cut_off_step);
        let recoveries_in_step = Rc::clone(&recoveries_in_step);
        conversation(&harness, move |title, prompt| {
            if is_port_lost_in_sleep && is_step_prompt(prompt) && title == SLEEP_STEP.title {
                screen.replug(SECOND_PORT_NAME);
                return reply("");
            }
            if is_step_prompt(prompt) {
                is_in_cut_off_step.set(title == CUT_OFF_STEP.title);
                if title == CUT_OFF_STEP.title {
                    return reply("");
                }
            }
            if is_in_cut_off_step.get() && prompt.contains(RECOVERY_QUESTION.text) {
                recoveries_in_step.set(recoveries_in_step.get() + 1);
                return reply(if recoveries_in_step.get() == 1 {
                    "2"
                } else {
                    "1"
                });
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                return reply("");
            }
            None
        })
    };

    let report = run_and_report(&harness, &mut talk);

    assert_eq!(recoveries_in_step.get(), 2);
    report
}

#[test]
fn a_run_that_answers_all_nine_steps_ends_with_exactly_none() {
    let report = run_all_nine_steps(false);

    assert!(report.iter().any(|line| line == NONE_LINE), "{report:?}");
    assert!(!report.iter().any(|line| line == NONE_SO_FAR_LINE));
}

#[test]
fn a_port_lost_in_the_sleep_is_no_reason_to_leave_the_none_out() {
    let report = run_all_nine_steps(true);

    assert!(expect_report_value(&report, "Port after sleep").starts_with("lost: "));
    assert!(report.iter().any(|line| line == NONE_LINE), "{report:?}");
}

#[test]
fn a_run_stopped_with_q_says_none_so_far() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, prompt| {
        is_step_prompt(prompt).then(|| reply("q")).flatten()
    });

    let report = run_and_report(&harness, &mut talk);

    assert!(
        report.iter().any(|line| line == NONE_SO_FAR_LINE),
        "{report:?}"
    );
    assert!(!report.iter().any(|line| line == NONE_LINE));
}

#[test]
fn a_run_that_skips_every_step_says_none_so_far() {
    let harness = Harness::new();
    let mut talk = conversation(&harness, |_, prompt| {
        is_step_prompt(prompt).then(|| reply("s")).flatten()
    });

    let report = run_and_report(&harness, &mut talk);

    assert!(
        report.iter().any(|line| line == NONE_SO_FAR_LINE),
        "{report:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// A port that is still held after a hung call

/// Blocks until released, at most 30 s.
#[derive(Clone)]
struct Latch(Arc<(Mutex<bool>, std::sync::Condvar)>);

impl Latch {
    fn new() -> Latch {
        Latch(Arc::new((Mutex::new(false), std::sync::Condvar::new())))
    }

    fn release(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }

    fn block(&self) {
        let guard = self.0.0.lock().unwrap();
        let _ = self
            .0
            .1
            .wait_timeout_while(guard, Duration::from_secs(30), |is_released| !*is_released)
            .unwrap();
    }
}

/// Blocks its next write once armed, while the Simulated screen's connection stays open.
struct BlockingWrite {
    inner: Box<dyn ScreenTransport>,
    is_armed: Arc<std::sync::atomic::AtomicBool>,
    latch: Latch,
}

impl ScreenTransport for BlockingWrite {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        if self
            .is_armed
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            self.latch.block();
        }
        self.inner.write_packet(bytes)
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        self.inner.read_reply(buffer, timeout)
    }
}

fn wait_until_port_is_closed(screen: &SimulatedScreen) {
    let limit = std::time::Instant::now() + Duration::from_secs(10);
    while screen.is_port_open() {
        assert!(std::time::Instant::now() < limit, "the port stayed open");
        thread::yield_now();
    }
}

#[test]
fn after_a_hung_write_a_port_that_stays_busy_gets_the_text_that_says_this_test_may_hold_it() {
    let harness = Harness::new();
    let latch = Latch::new();
    let is_armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut connect = {
        let harness = harness.clone();
        let latch = latch.clone();
        let is_armed = Arc::clone(&is_armed);
        move || -> Result<ConnectedScreen, ScreenTransportError> {
            let connected = harness.connect()?;
            Ok(ConnectedScreen {
                port_name: connected.port_name,
                transport: Box::new(BlockingWrite {
                    inner: connected.transport,
                    is_armed: Arc::clone(&is_armed),
                    latch: latch.clone(),
                }),
            })
        }
    };
    let look_again_asked = Rc::new(Cell::new(0));
    let mut talk = {
        let screen = harness.clone();
        let latch = latch.clone();
        let is_armed = Arc::clone(&is_armed);
        let look_again_asked = Rc::clone(&look_again_asked);
        conversation_for_steps(&harness, &[RED_STEP.title], move |title, prompt| {
            if is_step_prompt(prompt) && title == BLUE_SQUARE_STEP.title {
                is_armed.store(true, std::sync::atomic::Ordering::SeqCst);
                return reply("");
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                return reply("");
            }
            if prompt.contains(LOOK_AGAIN_PROMPT) {
                look_again_asked.set(look_again_asked.get() + 1);
                latch.release();
                wait_until_port_is_closed(&screen.screen);
                return reply("");
            }
            (is_step_prompt(prompt) && title == DARK_STEP.title).then(|| Some("q".to_owned()))
        })
    };

    run_logged(&mut connect, &mut talk).unwrap();

    let report = extract_report(talk.transcript());
    let value = expect_report_value(&report, "Blue square");
    assert!(value.starts_with("connection lost: "), "{value}");
    assert!(value.ends_with(PORT_HANG_REASON), "{value}");
    let transcript = talk.transcript();
    let first_line = PORT_HELD_AFTER_HANG_TEXT.lines().next().unwrap();
    assert_eq!(transcript.matches(first_line).count(), 1, "{transcript}");
    let held_at = transcript.find(PORT_HELD_AFTER_HANG_TEXT).unwrap();
    let could_not_at = transcript
        .find("Could not connect to the Screen: ")
        .unwrap();
    let look_again_at = transcript.rfind(LOOK_AGAIN_PROMPT).unwrap();
    assert!(could_not_at < held_at && held_at < look_again_at);
    assert_eq!(look_again_asked.get(), 1);
    assert!(transcript.contains(DARK_STEP.intro.lines().next().unwrap()));
}

#[test]
fn a_busy_port_after_an_ordinary_broken_answer_gets_no_such_text() {
    let harness = Harness::new();
    let mut talk = {
        let screen = harness.clone();
        conversation_for_steps(&harness, &[RED_STEP.title], move |_, prompt| {
            if prompt.contains(RED_QUESTION.text) {
                return reply(&pick(&RED_QUESTION, "Nothing changed, or it is dark"));
            }
            if prompt.contains(REPLUG_PROMPT.lines().next().unwrap()) {
                screen.replug("SIM1");
                screen.screen.set_port_busy(true);
                return reply("");
            }
            prompt
                .contains(LOOK_AGAIN_PROMPT)
                .then(|| Some("q".to_owned()))
        })
    };

    harness.run(&mut talk).unwrap();

    let transcript = talk.transcript();
    assert!(transcript.contains(LOOK_AGAIN_PROMPT));
    assert!(!transcript.contains(PORT_HELD_AFTER_HANG_TEXT.lines().next().unwrap()));
}
