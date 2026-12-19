// Keeps a second Core off a Data folder.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::PathBuf;

use crate::constants::data_folder::INSTANCE_LOCK_FILE_NAME;
use crate::platform::data_folder::DataFolder;

/// A locked file in the Data folder; dropping it releases the lock, and so does Windows when
/// the process dies.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

#[derive(Debug, thiserror::Error)]
pub enum InstanceLockError {
    #[error("the data folder is in use by another core")]
    Held,
    #[error("could not lock {path}")]
    Io { path: PathBuf, source: io::Error },
}

impl InstanceLock {
    pub fn acquire(data_folder: &DataFolder) -> Result<InstanceLock, InstanceLockError> {
        let path = data_folder.path().join(INSTANCE_LOCK_FILE_NAME);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| InstanceLockError::Io {
                path: path.clone(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => Ok(InstanceLock { _file: file }),
            Err(TryLockError::WouldBlock) => Err(InstanceLockError::Held),
            Err(TryLockError::Error(source)) => Err(InstanceLockError::Io { path, source }),
        }
    }
}
