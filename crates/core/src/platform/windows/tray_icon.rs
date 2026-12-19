// The icon in the Windows notification area, with its window and menu.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::{error, info, warn};
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, GetSystemMetricsForDpi,
    SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NINF_KEY, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, GetSystemMetrics, HICON, HMENU, LR_DEFAULTCOLOR,
    MF_GRAYED, MF_STRING, PostMessageW, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON,
    SM_MENUDROPALIGNMENT, SetForegroundWindow, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WM_CLOSE, WM_CONTEXTMENU,
    WM_NULL, WNDCLASSEXW, WS_OVERLAPPED,
};
use windows::core::PCWSTR;

use crate::constants::tray::{
    ICON_EVENT_MESSAGE, ICON_FORMAT_VERSION, NEW_VIEW_MESSAGE, TASKBAR_CREATED_MESSAGE,
    TRAY_ICON_ID, TRAY_WINDOW_CLASS,
};
use crate::platform::tray_icon::{TrayIcon, build_tooltip, escape_menu_label};
use crate::platform::tray_icon_image::{build_icon_resource, draw_tray_icon};
use crate::types::tray::{TrayAction, TrayMenuItem, TrayView};

/// The newest view and, once added, the window as a number: an `HWND` is not `Send`.
struct Slot {
    view: Option<TrayView>,
    window: Option<usize>,
}

/// The Core's icon in the notification area; every Windows call but `PostMessageW` runs on the
/// thread that called `add`.
pub struct WindowsTrayIcon {
    slot: Arc<Mutex<Slot>>,
}

impl WindowsTrayIcon {
    /// Creates nothing in Windows yet.
    pub fn new() -> WindowsTrayIcon {
        WindowsTrayIcon {
            slot: Arc::new(Mutex::new(Slot {
                view: None,
                window: None,
            })),
        }
    }
}

impl Default for WindowsTrayIcon {
    fn default() -> Self {
        WindowsTrayIcon::new()
    }
}

fn lock_slot(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    // The slot holds plain data that every holder leaves whole, so a poisoned lock is still good.
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

fn window_from_number(number: usize) -> HWND {
    HWND(number as *mut c_void)
}

/// Everything the window procedure needs; reached through a clone of the `Rc`, so a call that
/// ends the window while another is running leaves nothing dangling.
struct WindowState {
    window: HWND,
    slot: Arc<Mutex<Slot>>,
    taskbar_created_message: u32,
    on_action: Box<dyn Fn(TrayAction) + Send>,
    current_view: RefCell<Option<TrayView>>,
    is_version_set: Cell<bool>,
    is_menu_open: Cell<bool>,
    has_failed: Cell<bool>,
}

thread_local! {
    static WINDOW_STATE: RefCell<Option<Rc<WindowState>>> = const { RefCell::new(None) };
}

fn get_window_state() -> Option<Rc<WindowState>> {
    WINDOW_STATE
        .try_with(|state| state.try_borrow().ok().and_then(|state| state.clone()))
        .ok()
        .flatten()
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Destroys the icon on every way out.
struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: the icon came from `CreateIconFromResourceEx` and is destroyed once.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Destroys the menu on every way out.
struct OwnedMenu(HMENU);

impl Drop for OwnedMenu {
    fn drop(&mut self) {
        // SAFETY: the menu came from `CreatePopupMenu` and is destroyed once.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// Clears the "a menu is open" mark when the menu is done, however it ends.
struct MenuOpenMark<'a>(&'a Cell<bool>);

impl Drop for MenuOpenMark<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

#[derive(Debug, thiserror::Error)]
enum PlaceFailure {
    #[error("the icon cannot be created: {0}")]
    Icon(windows::core::Error),
    #[error("Windows did not take the icon")]
    NotifyRefused,
}

impl TrayIcon for WindowsTrayIcon {
    fn show(&self, view: TrayView) {
        let mut slot = lock_slot(&self.slot);
        slot.view = Some(view);
        if let Some(window) = slot.window {
            // SAFETY: `remove` takes the number out of the slot under this lock before it
            // destroys the window, so a number found here is a window of this program. The call
            // returns without waiting; a failed post leaves the view in the slot for the next one.
            let _ = unsafe {
                PostMessageW(
                    Some(window_from_number(window)),
                    NEW_VIEW_MESSAGE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    fn add(&self, on_action: Box<dyn Fn(TrayAction) + Send>) -> io::Result<()> {
        if get_window_state().is_some() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        // SAFETY: no pointers are passed. Without this Windows reports 16-pixel icons and
        // stretches the menu at any scaling; it stays set because this thread has no other window.
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let class_name = to_wide(TRAY_WINDOW_CLASS);
        let message_name = to_wide(TASKBAR_CREATED_MESSAGE);
        // SAFETY: `message_name` is a zero-terminated string that lives through the call.
        let taskbar_created_message =
            unsafe { RegisterWindowMessageW(PCWSTR(message_name.as_ptr())) };
        if taskbar_created_message == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: no pointers are passed; null asks for this program's own module.
        let module = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(io::Error::from)?;
        let instance = HINSTANCE(module.0);
        let window_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_window_procedure),
            hInstance: instance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: `window_class` and the class name behind it live through the call; Windows
        // copies both.
        if unsafe { RegisterClassExW(&raw const window_class) } == 0 {
            // SAFETY: reads the calling thread's last error, nothing else.
            if unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: the class name lives through the call. A top-level window with no parent and no
        // `WS_VISIBLE`: message-only windows get no TaskbarCreated broadcast.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(io::Error::from)?;
        let state = Rc::new(WindowState {
            window,
            slot: Arc::clone(&self.slot),
            taskbar_created_message,
            on_action,
            current_view: RefCell::new(None),
            is_version_set: Cell::new(false),
            is_menu_open: Cell::new(false),
            has_failed: Cell::new(false),
        });
        let is_stored = WINDOW_STATE
            .try_with(|stored| match stored.try_borrow_mut() {
                Ok(mut stored) => {
                    *stored = Some(state);
                    true
                }
                Err(_) => false,
            })
            .unwrap_or(false);
        if !is_stored {
            // SAFETY: the window was created above on this thread and nothing else knows it.
            let _ = unsafe { DestroyWindow(window) };
            return Err(io::Error::other("the tray icon's state cannot be stored"));
        }
        let mut slot = lock_slot(&self.slot);
        slot.window = Some(window.0 as usize);
        if slot.view.is_some() {
            // SAFETY: as in `show`: the number was just stored under this lock.
            let _ = unsafe { PostMessageW(Some(window), NEW_VIEW_MESSAGE, WPARAM(0), LPARAM(0)) };
        }
        Ok(())
    }

    fn remove(&self) {
        let Some(window_number) = lock_slot(&self.slot).window.take() else {
            return;
        };
        let window = window_from_number(window_number);
        let _ = WINDOW_STATE.try_with(|stored| {
            if let Ok(mut stored) = stored.try_borrow_mut() {
                *stored = None;
            }
        });
        let data = build_icon_data(window);
        // SAFETY: `data` lives through the call.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
        // SAFETY: the window was created on this thread, and `show` can no longer reach it.
        let _ = unsafe { DestroyWindow(window) };
    }
}

fn build_icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: TRAY_ICON_ID,
        ..NOTIFYICONDATAW::default()
    }
}

/// Runs on the main thread; no panic leaves it, because that would end the process.
unsafe extern "system" fn tray_window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        handle_window_message(window, message, wparam, lparam)
    }))
    .unwrap_or_else(|_| {
        error!("the tray icon's window panicked; the message is dropped");
        LRESULT(0)
    })
}

fn handle_window_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(state) = get_window_state() else {
        return run_default_procedure(window, message, wparam, lparam);
    };
    if message == NEW_VIEW_MESSAGE {
        place_icon(&state);
        LRESULT(0)
    } else if message == state.taskbar_created_message {
        state.is_version_set.set(false);
        place_icon(&state);
        LRESULT(0)
    } else if message == WM_CLOSE {
        // The default would destroy the window and leave the icon dead while the Core runs on.
        LRESULT(0)
    } else if message == ICON_EVENT_MESSAGE {
        handle_icon_event(&state, wparam, lparam);
        LRESULT(0)
    } else {
        run_default_procedure(window, message, wparam, lparam)
    }
}

fn run_default_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the arguments are the ones Windows gave to the window procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn handle_icon_event(state: &WindowState, wparam: WPARAM, lparam: LPARAM) {
    // The cast keeps the low 16 bits, where Windows puts the event.
    let event = u32::from(lparam.0 as u16);
    if event != WM_CONTEXTMENU && event != NIN_SELECT && event != (NIN_SELECT | NINF_KEY) {
        return;
    }
    // Two signed 16-bit numbers: the second monitor can lie left of or above the first.
    let x = i32::from(wparam.0 as i16);
    let y = i32::from((wparam.0 >> u16::BITS) as i16);
    open_menu(state, x, y);
}

/// Changes the icon, and adds it if Windows does not know it: one path for the first add, a status
/// change, an Explorer restart and a new scaling, so no timer is needed.
fn place_icon(state: &WindowState) {
    if let Some(view) = lock_slot(&state.slot).view.take() {
        *state.current_view.borrow_mut() = Some(view);
    }
    let Some(view) = state.current_view.borrow().clone() else {
        return;
    };
    match try_place_icon(state, &view) {
        Ok(()) => {
            if state.has_failed.replace(false) {
                info!("the tray icon is back");
            }
        }
        Err(failure) => {
            if !state.has_failed.replace(true) {
                warn!(%failure, "the tray icon cannot be shown; it is tried again with the next change");
            }
        }
    }
}

fn try_place_icon(state: &WindowState, view: &TrayView) -> Result<(), PlaceFailure> {
    // SAFETY: the window is this thread's own.
    let dpi = unsafe { GetDpiForWindow(state.window) };
    // SAFETY: no pointers are passed.
    let wanted_size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    let image = draw_tray_icon(view.icon, usize::try_from(wanted_size).unwrap_or(0));
    let resource = build_icon_resource(&image);
    let size = image.size as i32;
    // SAFETY: `resource` is a whole icon image that lives through the call, which copies it.
    let icon = unsafe {
        CreateIconFromResourceEx(
            &resource,
            true,
            ICON_FORMAT_VERSION,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
    .map_err(PlaceFailure::Icon)?;
    let icon = OwnedIcon(icon);
    let mut data = build_icon_data(state.window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = ICON_EVENT_MESSAGE;
    data.hIcon = icon.0;
    data.szTip = build_tooltip(&view.tooltip);
    if !notify(NIM_MODIFY, &data) {
        // An icon Windows forgot has lost its version too.
        state.is_version_set.set(false);
        if !notify(NIM_ADD, &data) {
            return Err(PlaceFailure::NotifyRefused);
        }
    }
    if !state.is_version_set.get() {
        let mut version_data = build_icon_data(state.window);
        version_data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if !notify(NIM_SETVERSION, &version_data) {
            return Err(PlaceFailure::NotifyRefused);
        }
        state.is_version_set.set(true);
    }
    Ok(())
}

fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: `data` is a whole structure with its size set, and lives through the call.
    unsafe { Shell_NotifyIconW(message, data) }.as_bool()
}

/// Opens the menu of the current view at a point and passes the chosen action on.
fn open_menu(state: &WindowState, x: i32, y: i32) {
    if state.is_menu_open.replace(true) {
        return;
    }
    let _mark = MenuOpenMark(&state.is_menu_open);
    let Some(view) = state.current_view.borrow().clone() else {
        return;
    };
    // SAFETY: no pointers are passed.
    let menu = match unsafe { CreatePopupMenu() } {
        Ok(menu) => OwnedMenu(menu),
        Err(error) => {
            warn!(%error, "the tray icon's menu cannot be created");
            return;
        }
    };
    for (position, item) in view.menu.iter().enumerate() {
        let (label, flags, id) = match item {
            TrayMenuItem::StatusLine { label } => (label, MF_STRING | MF_GRAYED, 0),
            TrayMenuItem::Action { label, .. } => (label, MF_STRING, position + 1),
        };
        let text = to_wide(&escape_menu_label(label));
        // SAFETY: `text` is a zero-terminated string that lives through the call, which copies it.
        if let Err(error) = unsafe { AppendMenuW(menu.0, flags, id, PCWSTR(text.as_ptr())) } {
            warn!(%error, "an entry of the tray icon's menu cannot be added");
        }
    }
    // SAFETY: no pointers are passed; without the foreground the menu stays open on a click elsewhere.
    let _ = unsafe { SetForegroundWindow(state.window) };
    // SAFETY: no pointers are passed.
    let alignment = if unsafe { GetSystemMetrics(SM_MENUDROPALIGNMENT) } == 0 {
        TPM_LEFTALIGN
    } else {
        TPM_RIGHTALIGN
    };
    // SAFETY: the menu and the window are alive; no borrow is held, because the menu runs its own
    // loop and calls the window procedure again.
    let chosen = unsafe {
        TrackPopupMenuEx(
            menu.0,
            (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | alignment).0,
            x,
            y,
            state.window,
            None,
        )
    };
    // SAFETY: the window is this thread's own; without it the next menu closes at once.
    let _ = unsafe { PostMessageW(Some(state.window), WM_NULL, WPARAM(0), LPARAM(0)) };
    drop(menu);
    let Ok(position) = usize::try_from(chosen.0) else {
        return;
    };
    if let Some(TrayMenuItem::Action { action, .. }) = position
        .checked_sub(1)
        .and_then(|index| view.menu.get(index))
    {
        (state.on_action)(*action);
    }
}
