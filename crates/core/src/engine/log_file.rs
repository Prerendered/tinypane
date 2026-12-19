// A log file that cannot outgrow its limit.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use crate::constants::log::ROTATED_LOG_SUFFIX;

/// Writes whole lines to one file and keeps one older file beside it.
///
/// It opens at the first write and again at the next one after an error, so a locked log
/// never stops the Core. It never panics: a panic under the subscriber's mutex would break
/// every later log call.
#[derive(Debug)]
pub struct LogFile {
    path: PathBuf,
    max_bytes: u64,
    file: Option<File>,
    length: u64,
}

impl LogFile {
    pub fn new(path: PathBuf, max_bytes: u64) -> LogFile {
        LogFile {
            path,
            max_bytes,
            file: None,
            length: 0,
        }
    }

    fn open_appending(&mut self) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.length = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let mut rotated_path = OsString::from(&self.path);
        rotated_path.push(ROTATED_LOG_SUFFIX);
        if fs::rename(&self.path, &rotated_path).is_ok() {
            return self.open_appending();
        }
        // The size cap wins over old lines when the old file cannot be replaced.
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)?;
        self.length = 0;
        self.file = Some(file);
        Ok(())
    }
}

impl Write for LogFile {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if self.file.is_none() {
            self.open_appending()?;
        }
        let line_length = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if self.length > 0 && self.length.saturating_add(line_length) > self.max_bytes {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("the log file is not open"));
        };
        if let Err(error) = file.write_all(line) {
            self.file = None;
            return Err(error);
        }
        self.length = self.length.saturating_add(line_length);
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
