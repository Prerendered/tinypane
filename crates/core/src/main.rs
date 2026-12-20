// Starts the core: the always-running, unprivileged process that owns the screen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

use tinypane_core::engine::core_start::{CoreError, format_exit_reason};
use tinypane_core::engine::start_options::parse_start_options;
use tinypane_core::engine::subcommand::run_subcommand;
use tinypane_core::platform::{attach_parent_console, build_platform, restrict_dll_search};

fn main() -> ExitCode {
    if let Err(error) = restrict_dll_search() {
        attach_parent_console();
        let _ = writeln!(
            io::stderr(),
            "tinypane-core: could not limit the DLL search to the system folder: {error}"
        );
        return ExitCode::FAILURE;
    }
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
