// Limits and facts about one start.

/// Enough to recognise a mistyped argument, short enough that the exit reason stays one line.
pub const MAX_LOGGED_ARGUMENT_CHARACTERS: usize = 40;

/// True in a build without a console window; the same condition as `windows_subsystem` in
/// `main.rs`, so change both together.
pub const IS_WINDOWLESS_BUILD: bool = cfg!(not(debug_assertions));
