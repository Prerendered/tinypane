// Everything the Bring-up test draws, says and asks, so no logic depends on a text.

use std::time::Duration;

use crate::constants::frame::FULL_FRAME_BYTES;
use crate::constants::screen::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::types::bring_up_test::{
    BringUpChoice, BringUpQuestion, BringUpStep, ChoiceOutcome, PixelWriteSizeFill,
};
use crate::types::frame::{DirtyRect, Rgb565};

/// The first argument of `tinypane-core` that starts the Bring-up test.
pub const BRING_UP_TEST_ARGUMENT: &str = "bring-up-test";

/// Medium, so that both brighter and dimmer can be seen.
pub const BRING_UP_BRIGHTNESS_PERCENT: u8 = 50;

/// As bright as the Screen gets.
pub const BRIGHT_PERCENT: u8 = 100;

/// Clearly darker than 50, still readable.
pub const DIM_PERCENT: u8 = 10;

/// Long enough to look up from the keyboard to the Screen.
pub const LOOK_TIME: Duration = Duration::from_secs(3);

/// The area of a fill.
pub const FULL_SCREEN: DirtyRect = DirtyRect {
    x: 0,
    y: 0,
    width: SCREEN_WIDTH,
    height: SCREEN_HEIGHT,
};

/// Off the edges and off the Tile borders, so a wrong position shows.
pub const BLUE_SQUARE: DirtyRect = DirtyRect {
    x: 10,
    y: 10,
    width: 32,
    height: 32,
};

/// An end corner that is off by one shifts each row by one more pixel, so the lines slant.
pub const LINES_BOX: DirtyRect = DirtyRect {
    x: 60,
    y: 140,
    width: 200,
    height: 200,
};

/// Wide enough to tell a slanted line from a straight one at arm's length.
pub const LINE_WIDTH: u16 = 20;

/// Marks which side of the box is the top.
pub const GREEN_BAR_HEIGHT: u16 = 40;

/// Full values, so a wrong colour order gives another pure colour.
pub const RED: Rgb565 = Rgb565::from_rgb(0xFF, 0, 0);

/// Full value, like `RED`.
pub const GREEN: Rgb565 = Rgb565::from_rgb(0, 0xFF, 0);

/// Full value, like `RED`.
pub const BLUE: Rgb565 = Rgb565::from_rgb(0, 0, 0xFF);

/// All bits set.
pub const WHITE: Rgb565 = Rgb565::from_rgb(0xFF, 0xFF, 0xFF);

/// No bit set.
pub const BLACK: Rgb565 = Rgb565::from_rgb(0, 0, 0);

/// One full-speed USB packet, a middle size, and the whole picture in one write.
pub const PIXEL_WRITE_SIZE_FILLS: [PixelWriteSizeFill; 3] = [
    PixelWriteSizeFill {
        write_bytes: 64,
        colour: GREEN,
        colour_name: "green",
    },
    PixelWriteSizeFill {
        write_bytes: 16_384,
        colour: BLUE,
        colour_name: "blue",
    },
    PixelWriteSizeFill {
        write_bytes: FULL_FRAME_BYTES,
        colour: WHITE,
        colour_name: "white",
    },
];

/// The upper half, cut at the end of a row.
pub const CUT_OFF_BYTES: usize = FULL_FRAME_BYTES / 2;

/// Windows needs a moment to list a Screen that was just plugged in.
pub const RECONNECT_INTERVAL: Duration = Duration::from_millis(500);

/// With `RECONNECT_INTERVAL` this gives a replugged Screen 10 s.
pub const RECONNECT_ATTEMPTS: u32 = 20;

/// Time enough to find the cable; after that the step ends without an unplug.
pub const UNPLUG_WAIT_LIMIT: Duration = Duration::from_secs(60);

/// For every call to the port, reads included. Well above the 2 s write timeout and any read
/// timeout in use (HELLO, 500 ms): a call that takes longer ignores its own timeout.
pub const PORT_HANG_LIMIT: Duration = Duration::from_secs(5);

/// The straight lines are the fourth picture, and only they tell a wrong end corner from a dead
/// Screen.
pub const MAX_BROKEN_ANSWERS_IN_A_ROW: u32 = 4;

/// Short names for the rows of the table in `docs/screen-protocol.md` an answer can point to.
pub const PROTOCOL_ROW_NAMES: [(u8, &str); 10] = [
    (3, "command packing"),
    (4, "one write per command"),
    (6, "brightness"),
    (7, "screen off and on"),
    (9, "bitmap command"),
    (10, "end corner"),
    (11, "colour and byte order"),
    (12, "pixel order"),
    (16, "pixel write size"),
    (17, "line settings"),
];

const ENTER_HINT: &str = "Press Enter to start (s = skip, q = stop and show the report)";

const SLEEP_ENTER_HINT: &str =
    "Press Enter when the PC is awake (s = skip, q = stop and show the report)";

/// Colour, byte order and the bitmap command.
pub const RED_STEP: BringUpStep = BringUpStep {
    title: "Red picture",
    intro: "The whole Screen turns red within about 2 seconds.",
    enter_hint: ENTER_HINT,
};

/// Position and size of an area.
pub const BLUE_SQUARE_STEP: BringUpStep = BringUpStep {
    title: "Blue square",
    intro: "A small blue square appears near a corner. The rest stays as it is.\n\
            Turn the Screen upright so that the square is at the top left.",
    enter_hint: ENTER_HINT,
};

/// Backlight off and on.
pub const DARK_STEP: BringUpStep = BringUpStep {
    title: "Dark and back",
    intro: "The Screen goes dark for 3 seconds. Then the same picture comes back.",
    enter_hint: ENTER_HINT,
};

/// The end corner and the order of pixels; a solid square looks the same one pixel narrower.
pub const LINES_STEP: BringUpStep = BringUpStep {
    title: "Straight lines",
    intro: "A box with black and white lines appears in the middle.\n\
            The lines run straight up and down. A green bar runs along the top of the box.",
    enter_hint: ENTER_HINT,
};

/// The direction of the Brightness level.
pub const BRIGHTNESS_STEP: BringUpStep = BringUpStep {
    title: "Brightness",
    intro: "The Screen gets bright for 3 seconds, then dim for 3 seconds.\n\
            Then it goes back to medium.",
    enter_hint: ENTER_HINT,
};

/// What the Screen and its port do while the PC sleeps.
pub const SLEEP_STEP: BringUpStep = BringUpStep {
    title: "PC sleep",
    intro: "Put the PC to sleep (Start, Power, Sleep). Look at the Screen for 10 seconds.\n\
            Then wake the PC and come back to this window. The Screen then turns blue.",
    enter_hint: SLEEP_ENTER_HINT,
};

/// Whether pixel bytes may be split in other ways.
pub const WRITE_SIZES_STEP: BringUpStep = BringUpStep {
    title: "Other write sizes",
    intro: "The Screen turns green, then blue, then white, with a question after each.\n\
            The green one can be slow. Wait until this window asks.",
    enter_hint: ENTER_HINT,
};

/// What brings the Screen back after a picture that never ended.
pub const CUT_OFF_STEP: BringUpStep = BringUpStep {
    title: "Picture cut off half-way",
    intro: "The Screen starts to turn blue and stops half-way, on purpose.\n\
            It may then look broken. If so, a later question tells you when to unplug it.",
    enter_hint: ENTER_HINT,
};

/// Last, because it power-cycles the Screen.
pub const UNPLUG_STEP: BringUpStep = BringUpStep {
    title: "Unplug while drawing",
    intro: "The Screen keeps changing between green and blue.\n\
            Pull its USB cable out of the PC while the colours change, and leave it out.",
    enter_hint: ENTER_HINT,
};

/// Asked after `RED_STEP`.
pub const RED_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What colour is the Screen now?",
    choices: &[
        BringUpChoice {
            text: "All red",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "All blue",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[11],
        },
        BringUpChoice {
            text: "All in one other colour",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[11],
        },
        BringUpChoice {
            text: "Only partly red, spotted or striped",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[9, 10, 16],
        },
        BringUpChoice {
            text: "Nothing changed, or it is dark",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[3, 4, 7, 9, 17],
        },
    ],
};

/// Asked after `BLUE_SQUARE_STEP`.
pub const BLUE_SQUARE_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What does the small square look like?",
    choices: &[
        BringUpChoice {
            text: "Blue, near the top left corner",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "In the right place, but green",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[11],
        },
        BringUpChoice {
            text: "In the right place, but another colour",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[11],
        },
        BringUpChoice {
            text: "In another place, or not square",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[3, 9, 10, 12],
        },
        BringUpChoice {
            text: "No square, or the picture is broken",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[3, 4, 9, 10],
        },
    ],
};

/// Asked after `DARK_STEP`.
pub const DARK_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What did the Screen do?",
    choices: &[
        BringUpChoice {
            text: "It went dark, then the same picture came back",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "It went dark, then came back with another picture",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[7],
        },
        BringUpChoice {
            text: "It went dark and stayed dark",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[7],
        },
        BringUpChoice {
            text: "It never went dark",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[7],
        },
    ],
};

/// Asked after `LINES_STEP`.
pub const LINES_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What do the lines look like?",
    choices: &[
        BringUpChoice {
            text: "Straight up and down, green bar at the top",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Slanted",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[10],
        },
        BringUpChoice {
            text: "Lying flat, or the green bar is not at the top",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[12],
        },
        BringUpChoice {
            text: "Straight, but in other colours",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[11],
        },
        BringUpChoice {
            text: "No box, or the picture is broken",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[3, 4, 9, 10, 16],
        },
    ],
};

/// Asked after `BRIGHTNESS_STEP`.
pub const BRIGHTNESS_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "How did the brightness change?",
    choices: &[
        BringUpChoice {
            text: "Bright first, then dim",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Dim first, then bright",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[6],
        },
        BringUpChoice {
            text: "It did not change",
            outcome: ChoiceOutcome::Wrong,
            suspect_rows: &[6],
        },
        BringUpChoice {
            text: "The picture broke or went away",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[6],
        },
    ],
};

/// Asked after `SLEEP_STEP`; what is normal is not known yet.
pub const SLEEP_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What did the Screen do while the PC was asleep?",
    choices: &[
        BringUpChoice {
            text: "It was dark",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "It kept showing the picture",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "It showed something else",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "I did not see it",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
    ],
};

/// Asked after each of `PIXEL_WRITE_SIZE_FILLS`.
pub const WRITE_SIZE_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "Is the whole Screen in that colour?",
    choices: &[
        BringUpChoice {
            text: "Yes, all of it",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "No, or it has spots or stripes",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[16],
        },
    ],
};

/// Asked after `CUT_OFF_STEP`; what is normal is not known yet.
pub const CUT_OFF_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What does the Screen show now?",
    choices: &[
        BringUpChoice {
            text: "The upper half is blue, the rest is as before",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Spots, stripes or wrong colours",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "It is dark",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Nothing changed",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Something else",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
    ],
};

/// Asked after the replug that follows `UNPLUG_STEP`; what is normal is not known yet.
pub const POWER_ON_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "What did the Screen show by itself after you plugged it in?",
    choices: &[
        BringUpChoice {
            text: "It was dark",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "All white",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "A picture or logo of its own",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "The last colour from before",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "Something else",
            outcome: ChoiceOutcome::Observed,
            suspect_rows: &[],
        },
    ],
};

/// Asked after a fill that shows whether the Screen follows commands again.
pub const RECOVERY_QUESTION: BringUpQuestion = BringUpQuestion {
    text: "Is the whole Screen in the new colour?",
    choices: &[
        BringUpChoice {
            text: "Yes, all of it",
            outcome: ChoiceOutcome::Expected,
            suspect_rows: &[],
        },
        BringUpChoice {
            text: "No",
            outcome: ChoiceOutcome::Broken,
            suspect_rows: &[],
        },
    ],
};

/// Told once, before the first step.
pub const INTRO_TEXT: &str = "\
This test draws pictures on your Screen and asks what you see.
Plan about 15 minutes. It installs nothing and changes nothing on your PC.

- Stand the Screen upright: tall, not wide.
- Look at the Screen, not at this window, after you press Enter.
- If a picture stays broken, unplug the Screen and plug it in again.
- The report appears only in this window, at the end. Nothing is saved.
- After 15 minutes without an answer the test ends and shows the report.
- Answer only when this window asks. Keys pressed earlier are thrown away.";

/// Asked when the Screen may no longer follow commands: a power-cycle brings it back.
pub const REPLUG_PROMPT: &str = "\
Unplug the Screen, wait 3 seconds and plug it in again.
Then press Enter (q = stop and show the report)";

/// Asked after the cable was pulled while drawing.
pub const PLUG_IN_PROMPT: &str = "\
Plug the Screen in again and look at what it shows by itself for 5 seconds.
Then press Enter (q = stop and show the report)";

/// What this command cannot check while it runs itself.
pub const MANUAL_CHECKS_TEXT: &str = "\
Please also check these by hand and add your answers to the report:
A. Does the last colour stay on the Screen now that this test has ended?
B. Start the TURMO app and run this command again. It must stop with one line
   that names the port, and the TURMO app must keep running.
C. Close the TURMO app, unplug the Screen and run this command again. It must
   stop with one line that says no Screen was found.";

/// The number of steps; the step prompt says "n of" this.
pub const BRING_UP_STEP_COUNT: usize = 9;

/// Longer than any step needs, so it only ends a run nobody is at.
pub const ANSWER_WAIT_LIMIT: Duration = Duration::from_secs(15 * 60);

/// The limit is counted in slices, so hours of PC sleep use up one slice and not the limit.
pub const ANSWER_WAIT_SLICE: Duration = Duration::from_secs(1);

/// Shown in panic log lines.
pub const KEYBOARD_THREAD_NAME: &str = "bring-up keyboard";

/// Shown in panic log lines.
pub const PORT_THREAD_NAME: &str = "bring-up port";

/// Like the 220 KB/s of the protocol table.
pub const BYTES_PER_KILOBYTE: u64 = 1000;

/// The time is counted in microseconds, the speed per second.
pub const MICROSECONDS_PER_SECOND: u128 = 1_000_000;

/// Keeps a zero time from dividing by zero.
pub const SHORTEST_MEASURED_TIME: Duration = Duration::from_micros(1);

/// Typed instead of Enter to skip a step.
pub const SKIP_KEY: &str = "s";

/// Typed at any prompt to end the run with its report.
pub const STOP_KEY: &str = "q";

/// Typed at a question to draw the picture again.
pub const REPEAT_KEY: &str = "r";

/// The first line of every run.
pub const RUN_TITLE: &str = "TinyPane Bring-up test";

/// Told first of all when the input is not a keyboard.
pub const PIPED_INPUT_NOTICE: &str = "The input is not a keyboard, so it is taken line by line and early keys can answer a later question. Use PowerShell or Windows Terminal for a real Screen.";

/// Told first on the Simulated screen, so nobody mistakes the answers for real ones.
pub const SIMULATED_NOTICE: &str =
    "This is the Simulated screen. The answers say nothing about a real one.";

/// Under every question that cannot draw again.
pub const ANSWER_HINT: &str = "Type the number and press Enter";

/// Under the questions of steps that can draw again.
pub const ANSWER_OR_REPEAT_HINT: &str = "Type the number and press Enter (r = show it again)";

/// Asked when the Screen could not be found after a replug.
pub const LOOK_AGAIN_PROMPT: &str = "Press Enter to look again (q = stop and show the report)";

/// Told when the port is busy after a hung call, so nobody looks for another program.
pub const PORT_HELD_AFTER_HANG_TEXT: &str = "\
An earlier call to the port did not end, so this test may hold it itself.
Unplug the Screen, wait 3 seconds, plug it in again and press Enter.
If it stays like this, stop with q and run this command again.";

/// Told before the backlight goes off.
pub const GOING_DARK_TEXT: &str = "Now the Screen goes dark.";

/// Told before the backlight goes on.
pub const COMING_BACK_TEXT: &str = "Now the picture comes back.";

/// Told before the brightest level.
pub const BRIGHT_TEXT: &str = "Now bright.";

/// Told before the dim level.
pub const DIM_TEXT: &str = "Now dim.";

/// Told before the port is opened again without a replug.
pub const REOPEN_TEXT: &str = "\
Now TinyPane opens the port again and turns the whole Screen green,
without unplugging.";

/// Told before the fill that follows the replug of the last step.
pub const RED_AFTER_REPLUG_TEXT: &str = "Now the whole Screen turns red.";

/// Told when nobody answered; names the minutes of `ANSWER_WAIT_LIMIT`.
pub const NO_ANSWER_TEXT: &str = "No answer for 15 minutes, so the test ends here.";

/// What a hung call reports, so the reason reads the same in every step.
pub const PORT_HANG_REASON: &str = "the call did not end in time";

/// The line above the text the user pastes back.
pub const REPORT_FIRST_LINE: &str = "===== REPORT - copy from here =====";

/// The line below the text the user pastes back.
pub const REPORT_LAST_LINE: &str = "===== to here =====";

/// The value of a step that was skipped.
pub const SKIPPED_VALUE: &str = "skipped";

/// The value of a port that survived the PC's sleep.
pub const PORT_STILL_OPEN_VALUE: &str = "still open";

/// Some Screens never answer HELLO, and the run goes on without.
pub const NO_HELLO_REPLY_VALUE: &str = "none (some Screens never answer)";

/// The value of the suspect rows when no answer pointed to one.
pub const NO_SUSPECT_ROWS: &str = "none";

/// The same for a run in which a step was skipped, cut short or never reached.
pub const NO_SUSPECT_ROWS_SO_FAR: &str = "none so far, but not every step was answered";

/// Label of the port in the report.
pub const PORT_LABEL: &str = "Port";

/// Label of the first HELLO reply.
pub const HELLO_REPLY_LABEL: &str = "HELLO reply";

/// Label of a HELLO reply that differs from the first one.
pub const LATER_HELLO_REPLY_LABEL: &str = "HELLO reply on a later connect";

/// Label of the size of the pixel writes the steps use.
pub const PIXEL_WRITE_SIZE_LABEL: &str = "Pixel write size";

/// Label of the speed measured in the first step.
pub const LINK_SPEED_LABEL: &str = "Link speed";

/// Stands behind the link speed: bytes the driver still holds at that moment are not counted.
pub const LINK_SPEED_NOTE: &str = "until the port took the last write";

/// Label of the step a run that ended early was in.
pub const STOPPED_LABEL: &str = "Stopped at";

/// Label of what the open port did over the PC's sleep.
pub const PORT_AFTER_SLEEP_LABEL: &str = "Port after sleep";

/// Label of the answer to the fill after the PC's sleep.
pub const PICTURE_AFTER_SLEEP_LABEL: &str = "Full picture after sleep";

/// Label of the answer to the fill after opening the port again.
pub const PICTURE_WITHOUT_UNPLUGGING_LABEL: &str = "Full picture without unplugging";

/// Label of the answer to the fill after a replug that followed a cut-off picture.
pub const PICTURE_AFTER_UNPLUGGING_LABEL: &str = "Full picture after unplugging";

/// Label of what the Screen showed by itself after the last replug.
pub const POWER_ON_LABEL: &str = "Power-on";

/// Label of the port after the last replug.
pub const PORT_AFTER_REPLUG_LABEL: &str = "Port after replug";

/// Label of the answer to the fill after the last replug.
pub const PICTURE_AFTER_REPLUG_LABEL: &str = "Full picture after replug";
