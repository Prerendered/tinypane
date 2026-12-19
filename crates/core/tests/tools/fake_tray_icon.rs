// A Tray icon that records what it was told to show.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tinypane_core::platform::tray_icon::TrayIcon;
use tinypane_core::types::quit::QuitReason;
use tinypane_core::types::tray::{TrayAction, TrayMenuItem, TrayView};

/// Only stops a hang: the machine may be saturated, so no test asserts that something was fast.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

type ActionCallback = Box<dyn Fn(TrayAction) + Send>;
type QuitCallback = Box<dyn Fn(QuitReason) + Send>;

#[derive(Default)]
struct State {
    views: Vec<TrayView>,
    is_added: bool,
    is_add_failing: bool,
    closed_menu_count: usize,
    is_show_held: bool,
    /// Calls of `show` that wait in the hold.
    held_show_count: usize,
}

/// The callbacks of the last `add`. Each has a lock of its own and none is the lock of the
/// views: a callback runs for the whole Quit sequence, and that sequence shows, closes the menu
/// and asks `is_added` on this same fake. They stay after `remove`, as a message that Windows
/// still holds could still reach them.
#[derive(Clone)]
struct Callbacks {
    on_action: Arc<Mutex<ActionCallback>>,
    on_quit_request: Arc<Mutex<QuitCallback>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    callbacks: Mutex<Option<Callbacks>>,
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
            .unwrap_or_else(PoisonError::into_inner)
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
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        state
    }

    /// The callbacks of the last `add`; fails the test when there never was one.
    fn read_callbacks(&self) -> Callbacks {
        self.shared
            .callbacks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .expect("the Tray icon was never added, so there is nothing to call")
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
        drop(self.wait_until("the icon to be added", |state| state.is_added));
    }

    /// Never waits for a callback that is running.
    pub fn is_added(&self) -> bool {
        self.lock().is_added
    }

    pub fn set_add_failing(&self, is_failing: bool) {
        self.lock().is_add_failing = is_failing;
    }

    /// Does what a click on a menu entry does, on the calling thread, and returns when the
    /// callback returns; no lock on the views is held meanwhile. Fails the test when the icon was
    /// not added or the newest view's menu has no such entry.
    pub fn choose(&self, action: TrayAction) {
        let callbacks = {
            let state = self.lock();
            assert!(
                state.is_added,
                "the Tray icon was not added, so nothing can be chosen"
            );
            let view = state.views.last().expect("no view was shown yet");
            let has_entry = view.menu.iter().any(|item| {
                matches!(item, TrayMenuItem::Action { action: offered, .. } if *offered == action)
            });
            assert!(has_entry, "the menu has no entry for {action:?}: {view:?}");
            self.read_callbacks()
        };
        let on_action = callbacks
            .on_action
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        on_action(action);
    }

    /// Does what Windows does at sign-out, shutdown or an installer: calls `on_quit_request` on
    /// the calling thread and returns when it returns. Fails the test when the icon is not added.
    pub fn request_quit(&self, reason: QuitReason) {
        assert!(
            self.is_added(),
            "the Tray icon was not added, so Windows cannot ask it to Quit"
        );
        self.call_quit_request(reason);
    }

    /// Like `request_quit`, for a message that reaches the callback after the icon was taken
    /// away; it does not need the icon to be added.
    pub fn request_quit_after_removal(&self, reason: QuitReason) {
        self.call_quit_request(reason);
    }

    fn call_quit_request(&self, reason: QuitReason) {
        let callbacks = self.read_callbacks();
        let on_quit_request = callbacks
            .on_quit_request
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        on_quit_request(reason);
    }

    /// How often `close_menu` was called.
    pub fn closed_menu_count(&self) -> usize {
        self.lock().closed_menu_count
    }

    /// From now on `show` blocks its caller, which is the Engine: it cannot end meanwhile.
    pub fn hold_shows(&self) {
        self.lock().is_show_held = true;
    }

    pub fn release_shows(&self) {
        self.lock().is_show_held = false;
        self.shared.changed.notify_all();
    }

    /// Waits until a call of `show` is blocked in the hold.
    pub fn wait_until_show_is_held(&self) {
        drop(self.wait_until("a show to be held", |state| state.held_show_count > 0));
    }
}

impl TrayIcon for FakeTrayIcon {
    fn show(&self, view: TrayView) {
        let deadline = Instant::now() + WAIT_LIMIT;
        let mut state = self.lock();
        if state.is_show_held {
            state.held_show_count += 1;
            self.shared.changed.notify_all();
            while state.is_show_held {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                state = self
                    .shared
                    .changed
                    .wait_timeout(state, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            state.held_show_count -= 1;
        }
        state.views.push(view);
        drop(state);
        self.shared.changed.notify_all();
    }

    fn add(
        &self,
        on_action: Box<dyn Fn(TrayAction) + Send>,
        on_quit_request: Box<dyn Fn(QuitReason) + Send>,
    ) -> io::Result<()> {
        let mut state = self.lock();
        if state.is_add_failing {
            return Err(io::Error::other("the fake Tray icon cannot be added"));
        }
        *self
            .shared
            .callbacks
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Callbacks {
            on_action: Arc::new(Mutex::new(on_action)),
            on_quit_request: Arc::new(Mutex::new(on_quit_request)),
        });
        state.is_added = true;
        drop(state);
        self.shared.changed.notify_all();
        Ok(())
    }

    fn close_menu(&self) {
        self.lock().closed_menu_count += 1;
        self.shared.changed.notify_all();
    }

    fn remove(&self) {
        self.lock().is_added = false;
        self.shared.changed.notify_all();
    }
}
