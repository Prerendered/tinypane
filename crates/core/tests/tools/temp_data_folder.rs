// A Data folder of its own for each test, removed afterwards.

use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};

static FOLDER_COUNT: AtomicUsize = AtomicUsize::new(0);

/// A unique, empty folder under the OS temp folder that is removed when this is dropped.
///
/// The process id and a counter make the name unique, so tests running side by side never
/// share a folder and none of them touches the user's own Data folder.
#[derive(Debug)]
pub struct TempDataFolder {
    path: PathBuf,
}

impl TempDataFolder {
    pub fn create() -> TempDataFolder {
        let count = FOLDER_COUNT.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("tinypane-test-{}-{count}", process::id()));
        fs::create_dir_all(&path).unwrap();
        TempDataFolder { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDataFolder {
    fn drop(&mut self) {
        // A file still held open by a stray process must not fail the test that is ending.
        let _ = fs::remove_dir_all(&self.path);
    }
}
