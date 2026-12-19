// The OS services of the Core, faked so no test reaches the real ones.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tinypane_core::platform::CorePlatform;
use tinypane_core::platform::data_folder::{DataFolderError, DataFolderLocator};
use tinypane_core::platform::process_rights::ProcessRights;

use crate::tools::fake_power_events::FakePowerEvents;
use crate::tools::fake_process_exit::FakeProcessExit;
use crate::tools::fake_tray_icon::FakeTrayIcon;

/// Answers the rights check the way a test chose: admin or not, or a failing check.
struct FakeProcessRights {
    answer: Option<bool>,
}

impl ProcessRights for FakeProcessRights {
    fn is_admin(&self) -> io::Result<bool> {
        self.answer
            .ok_or_else(|| io::Error::other("the fake rights check failed"))
    }
}

/// Fails the test when asked, so a test that forgot to give a Data folder cannot reach
/// `%LOCALAPPDATA%\TinyPane`.
struct ForbiddenLocator;

impl DataFolderLocator for ForbiddenLocator {
    fn get_default_path(&self) -> Result<PathBuf, DataFolderError> {
        panic!("a test asked for the default Data folder; give it a path");
    }
}

/// Gives the path a test chose and counts how often it was asked.
pub struct RecordingLocator {
    path: PathBuf,
    ask_count: Arc<AtomicUsize>,
}

impl RecordingLocator {
    /// The locator and a counter of its calls that stays readable after the locator is lent out.
    pub fn new(path: PathBuf) -> (RecordingLocator, Arc<AtomicUsize>) {
        let ask_count = Arc::new(AtomicUsize::new(0));
        let locator = RecordingLocator {
            path,
            ask_count: Arc::clone(&ask_count),
        };
        (locator, ask_count)
    }
}

impl DataFolderLocator for RecordingLocator {
    fn get_default_path(&self) -> Result<PathBuf, DataFolderError> {
        self.ask_count.fetch_add(1, Ordering::SeqCst);
        Ok(self.path.clone())
    }
}

/// A platform whose token is or is not an administrator's and whose locator fails the test.
pub fn build_fake_platform(is_admin: bool) -> CorePlatform {
    CorePlatform {
        process_rights: Box::new(FakeProcessRights {
            answer: Some(is_admin),
        }),
        data_folder_locator: Box::new(ForbiddenLocator),
        tray_icon: Arc::new(FakeTrayIcon::default()),
        power_events: Box::new(FakePowerEvents::default()),
        process_exit: Arc::new(FakeProcessExit::default()),
    }
}

/// A platform whose rights check itself fails.
pub fn build_fake_platform_with_failing_rights() -> CorePlatform {
    CorePlatform {
        process_rights: Box::new(FakeProcessRights { answer: None }),
        data_folder_locator: Box::new(ForbiddenLocator),
        tray_icon: Arc::new(FakeTrayIcon::default()),
        power_events: Box::new(FakePowerEvents::default()),
        process_exit: Arc::new(FakeProcessExit::default()),
    }
}

/// A locator that fails the test when asked, for calls that take a locator but must not use it.
pub fn build_forbidden_locator() -> Box<dyn DataFolderLocator> {
    Box::new(ForbiddenLocator)
}
