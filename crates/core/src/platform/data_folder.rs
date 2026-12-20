// Finds the Data folder and reads and writes the Core's files in it.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use crate::constants::data_folder::{BROKEN_FILE_SUFFIX, TEMPORARY_FILE_SUFFIX};

/// Behind a trait because finding the folder is the OS's part, and a test must not reach the real one.
pub trait DataFolderLocator: Send + Sync {
    fn get_default_path(&self) -> Result<PathBuf, DataFolderError>;
}

#[derive(Debug, thiserror::Error)]
pub enum DataFolderError {
    #[error("could not find the default data folder")]
    NoDefaultPath { source: io::Error },
    #[error("could not use {path}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is larger than {max_bytes} bytes")]
    TooLarge { path: PathBuf, max_bytes: usize },
    #[error("{file_name:?} is not one plain file name")]
    InvalidFileName { file_name: String },
}

#[derive(Debug, Clone)]
pub struct DataFolder {
    path: PathBuf,
}

impl DataFolder {
    /// Makes the path absolute and creates the folder.
    pub fn open(path: &Path) -> Result<DataFolder, DataFolderError> {
        let absolute_path = std::path::absolute(path).map_err(|source| io_error(path, source))?;
        fs::create_dir_all(&absolute_path).map_err(|source| io_error(&absolute_path, source))?;
        Ok(DataFolder {
            path: absolute_path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `None` when the file is missing; longer than `max_bytes` is `TooLarge`.
    pub fn read_file(
        &self,
        file_name: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, DataFolderError> {
        check_file_name(file_name)?;
        let file_path = self.path.join(file_name);
        let file = match File::open(&file_path) {
            Ok(file) => file,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(io_error(&file_path, source)),
        };
        let mut bytes = Vec::new();
        // One byte more than allowed, so a file over the limit is told apart from one at it.
        let read_limit = u64::try_from(max_bytes)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        file.take(read_limit)
            .read_to_end(&mut bytes)
            .map_err(|source| io_error(&file_path, source))?;
        if bytes.len() > max_bytes {
            return Err(DataFolderError::TooLarge {
                path: file_path,
                max_bytes,
            });
        }
        Ok(Some(bytes))
    }

    /// Writes a temporary file beside the target and renames it over, so a crash leaves the
    /// old file or the new one, never half of one. On error the old file is untouched.
    pub fn write_file(&self, file_name: &str, bytes: &[u8]) -> Result<(), DataFolderError> {
        check_file_name(file_name)?;
        let file_path = self.path.join(file_name);
        let temporary_path = self
            .path
            .join(format!("{file_name}{TEMPORARY_FILE_SUFFIX}"));
        let result = write_synced(&temporary_path, bytes)
            .and_then(|()| fs::rename(&temporary_path, &file_path));
        if let Err(source) = result {
            let _ = fs::remove_file(&temporary_path);
            return Err(io_error(&file_path, source));
        }
        Ok(())
    }

    /// Moves an unreadable file aside, replacing an earlier `.broken` one.
    pub fn rename_broken_file(&self, file_name: &str) -> Result<PathBuf, DataFolderError> {
        check_file_name(file_name)?;
        let file_path = self.path.join(file_name);
        let broken_path = self.path.join(format!("{file_name}{BROKEN_FILE_SUFFIX}"));
        fs::rename(&file_path, &broken_path).map_err(|source| io_error(&file_path, source))?;
        Ok(broken_path)
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn io_error(path: &Path, source: io::Error) -> DataFolderError {
    DataFolderError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// One normal path component, the same on every OS: no separator, drive, stream or control character.
fn check_file_name(file_name: &str) -> Result<(), DataFolderError> {
    let mut components = Path::new(file_name).components();
    let is_plain = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) && !file_name.contains(['/', '\\', ':'])
        && !file_name.chars().any(char::is_control);
    if is_plain {
        Ok(())
    } else {
        Err(DataFolderError::InvalidFileName {
            file_name: file_name.to_owned(),
        })
    }
}
