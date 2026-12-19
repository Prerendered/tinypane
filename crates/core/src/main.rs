// Starts the core: the always-running, unprivileged process that owns the screen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

use tinypane_core::engine::core_start::{CoreError, format_exit_reason};
use tinypane_core::engine::start_options::parse_start_options;
use tinypane_core::engine::subcommand::run_subcommand;
use tinypane_core::platform::{attach_parent_console, build_platform};

fn main() -> ExitCode {
    let outcome = parse_start_options(env::args_os().skip(1), |name| env::var_os(name))
        .map_err(CoreError::from)
        .and_then(|options| run_subcommand(&options, &build_platform()));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let reason = format_exit_reason(&error);
            tracing::error!(reason, "the core exits");
            attach_parent_console();
            // Nobody is left to tell when even stderr is gone; `eprintln!` would panic on it.
            let _ = writeln!(io::stderr(), "tinypane-core: {reason}");
            ExitCode::FAILURE
        }
    }
}
