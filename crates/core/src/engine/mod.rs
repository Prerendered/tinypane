// The single task that owns the core's mutable state and wires the features together.

pub mod bring_up;
pub mod core_start;
pub mod engine_poster;
pub mod engine_task;
pub mod log_file;
pub mod logging;
pub mod power;
pub mod quit;
pub mod redraw_schedule;
pub mod screen;
pub mod settings;
pub mod simulated_screen_control;
pub mod start_options;
pub mod subcommand;
pub mod task;
pub mod tray;
