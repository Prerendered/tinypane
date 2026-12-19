// A Tray icon that records what it was told to show.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tinypane_core::platform::tray_icon::TrayIcon;
use tinypane_core::types::tray::{TrayAction, TrayMenuItem, TrayView};

/// Only stops a hang: the machine may be saturated, so no test asserts that something was fast.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

type ActionCallback = Box<dyn Fn(TrayAction) + Send>;

#[derive(Default)]
struct State {
    views: Vec<TrayView>,
    on_action: Option<ActionCallback>,
    is_add_failing: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Records every view shown and never touches Windows. Clones share one state, so a test keeps a
/// clone while the Core owns the other.
#[derive(Clone, Default)]
pub struct FakeTrayIcon {
    shared: Arc<Shared>,
}

impl FakeTrayIcon {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Waits until `is_ready` holds for the state, or fails the test after the limit.
    fn wait_until(&self, what: &str, is_ready: impl Fn(&State) -> bool) -> MutexGuard<'_, State> {
        let deadline = Instant::now() + WAIT_LIMIT;
        let mut state = self.lock();
        while !is_ready(&state) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "the fake Tray icon waited {WAIT_LIMIT:?} for {what}; the views shown were {:#?}",
                state.views
            );
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        state
    }

    pub fn shown_views(&self) -> Vec<TrayView> {
        self.lock().views.clone()
    }

    /// Waits until the **newest** view fits; an older one that fitted does not count.
    pub fn wait_for_view(&self, is_expected: impl Fn(&TrayView) -> bool) -> TrayView {
        let state = self.wait_until("the newest view to fit", |state| {
            state.views.last().is_some_and(&is_expected)
        });
        state.views.last().cloned().unwrap()
    }

    /// Waits until that many views were shown, and returns all of them.
    pub fn wait_for_view_count(&self, count: usize) -> Vec<TrayView> {
        let state = self.wait_until(&format!("{count} views"), |state| {
            state.views.len() >= count
        });
        state.views.clone()
    }

    pub fn wait_until_added(&self) {
        drop(self.wait_until("the icon to be added", |state| state.on_action.is_some()));
    }

    pub fn is_added(&self) -> bool {
        self.lock().on_action.is_some()
    }

    pub fn set_add_failing(&self, is_failing: bool) {
        self.lock().is_add_failing = is_failing;
    }

    /// Does what a click on a menu entry does; no menu has an entry yet, so no test calls it.
    /// Fails the test when the icon was not added or the
    /// newest view's menu has no such entry.
    #[allow(dead_code)]
    pub fn choose(&self, action: TrayAction) {
        let state = self.lock();
        let on_action = state
            .on_action
            .as_ref()
            .expect("the Tray icon was not added, so nothing can be chosen");
        let view = state.views.last().expect("no view was shown yet");
        let has_entry = view.menu.iter().any(|item| {
            matches!(item, TrayMenuItem::Action { action: offered, .. } if *offered == action)
        });
        assert!(has_entry, "the menu has no entry for {action:?}: {view:?}");
        on_action(action);
    }
}

impl TrayIcon for FakeTrayIcon {
    fn show(&self, view: TrayView) {
        self.lock().views.push(view);
        self.shared.changed.notify_all();
    }

    fn add(&self, on_action: Box<dyn Fn(TrayAction) + Send>) -> io::Result<()> {
        let mut state = self.lock();
        if state.is_add_failing {
            return Err(io::Error::other("the fake Tray icon cannot be added"));
        }
        state.on_action = Some(on_action);
        drop(state);
        self.shared.changed.notify_all();
        Ok(())
    }

    fn remove(&self) {
        self.lock().on_action = None;
        self.shared.changed.notify_all();
    }
}
