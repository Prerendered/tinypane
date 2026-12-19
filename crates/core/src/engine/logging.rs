// Sends log lines and panics to the log file.

use std::io::stderr;
use std::sync::Mutex;

use tracing::{Level, Subscriber};
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

use crate::constants::log::{LOG_FILE_PATH, MAX_LOG_FILE_BYTES};
use crate::engine::log_file::LogFile;
use crate::platform::data_folder::DataFolder;

/// INFO and above, in UTC, one line per event.
///
/// Internal errors are not printed: the default prints with `eprintln!`, which panics on a
/// closed stderr. Text from outside the process is logged with `?`, which keeps a line break
/// from forging a log line.
pub fn build_log_subscriber(
    log_file: LogFile,
    is_copied_to_stderr: bool,
) -> impl Subscriber + Send + Sync {
    let file_writer = Mutex::new(log_file);
    let writer = if is_copied_to_stderr {
        BoxMakeWriter::new(stderr.and(file_writer))
    } else {
        BoxMakeWriter::new(file_writer)
    };
    tracing_subscriber::fmt()
        .with_max_level(Level::INFO)
        .with_ansi(false)
        .log_internal_errors(false)
        .with_writer(writer)
        .finish()
}

/// An already installed subscriber is kept.
pub fn install_logging(data_folder: &DataFolder) {
    let log_file = LogFile::new(data_folder.path().join(LOG_FILE_PATH), MAX_LOG_FILE_BYTES);
    let subscriber = build_log_subscriber(log_file, cfg!(debug_assertions));
    let _ = tracing::subscriber::set_global_default(subscriber);
    install_panic_hook();
}

/// Logs every panic, then lets the previous hook run.
pub fn install_panic_hook() {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let location = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(
            thread = thread.name().unwrap_or("unnamed"),
            location = %location,
            reason = ?info.payload_as_str(),
            "a thread panicked"
        );
        previous_hook(info);
    }));
}
