// The parts the Bring-up test is written from: steps, questions, answers and report lines.

use crate::types::frame::Rgb565;

/// What an answer means for the rest of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceOutcome {
    Expected,
    Wrong,
    /// The Screen may no longer follow commands, so the user replugs it before the next picture.
    Broken,
    /// Nothing is right or wrong here; the answer is only noted.
    Observed,
}

/// One numbered answer to a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BringUpChoice {
    pub text: &'static str,
    pub outcome: ChoiceOutcome,
    /// Rows of the table in `docs/screen-protocol.md` that this answer points to.
    pub suspect_rows: &'static [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BringUpQuestion {
    pub text: &'static str,
    pub choices: &'static [BringUpChoice],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BringUpStep {
    pub title: &'static str,
    pub intro: &'static str,
    pub enter_hint: &'static str,
}

/// A fill of the whole Screen that tries one size of pixel write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelWriteSizeFill {
    pub write_bytes: usize,
    pub colour: Rgb565,
    pub colour_name: &'static str,
}

/// One line of the Bring-up report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BringUpFinding {
    pub label: String,
    pub value: String,
}
