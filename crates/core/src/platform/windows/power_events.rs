// Windows telling the Core that the PC is about to sleep or has woken.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Mutex, PoisonError};

use tracing::{error, warn};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerRegisterSuspendResumeNotification,
    PowerUnregisterSuspendResumeNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMRESUMESUSPEND,
    PBT_APMSUSPEND,
};

use crate::platform::power_events::{PowerEventSubscription, PowerEvents};
use crate::types::power::{PowerEvent, PowerEventHandler};

/// What the callback of Windows gets back; emptied when the subscription ends.
type PowerContext = Mutex<Option<PowerEventHandler>>;

/// Registers for suspend and resume with Windows.
pub struct WindowsPowerEvents;

struct WindowsPowerSubscription {
    registration: HPOWERNOTIFY,
    context: &'static PowerContext,
}

impl PowerEventSubscription for WindowsPowerSubscription {}

impl PowerEvents for WindowsPowerEvents {
    /// The context and the parameters are leaked on purpose: Windows does not say whether a
    /// callback can still run after unregistering, nor whether it copies the parameters. The
    /// Core subscribes once, so this costs a few bytes.
    fn subscribe(&self, handler: PowerEventHandler) -> io::Result<Box<dyn PowerEventSubscription>> {
        let context: &'static PowerContext = Box::leak(Box::new(Mutex::new(Some(handler))));
        let parameters = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(power_callback),
            Context: ptr::from_ref(context).cast::<c_void>().cast_mut(),
        }));
        let mut registration: *mut c_void = ptr::null_mut();
        // SAFETY: `parameters` is a leaked allocation that is never freed, so it is valid for
        // the call and for as long as Windows may read it; `registration` is valid for the
        // write. With `DEVICE_NOTIFY_CALLBACK` the recipient is a pointer to those parameters.
        let code = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                HANDLE(ptr::from_mut(parameters).cast::<c_void>()),
                &raw mut registration,
            )
        };
        if code != ERROR_SUCCESS {
            // Nothing was registered: the handler is taken out; the leaked pair stays unused.
            context
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            return Err(io::Error::from_raw_os_error(code.0 as i32));
        }
        Ok(Box::new(WindowsPowerSubscription {
            registration: HPOWERNOTIFY(registration as isize),
            context,
        }))
    }
}

impl Drop for WindowsPowerSubscription {
    /// No new handler call starts after it. A call already running is not waited for here: a
    /// suspend call can last the whole sleep.
    fn drop(&mut self) {
        // The guard ends with the statement; the handler is dropped after the unregistration.
        let handler = self
            .context
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // SAFETY: `registration` came from a successful register call and is unregistered once.
        let code = unsafe { PowerUnregisterSuspendResumeNotification(self.registration) };
        if code != ERROR_SUCCESS {
            warn!(
                code = code.0,
                "could not unregister from sleep and wake-up events"
            );
        }
        drop(handler);
    }
}

/// `None` unless `event_type` is a suspend or one of the three resumes.
pub fn parse_power_event(event_type: u32) -> Option<PowerEvent> {
    match event_type {
        PBT_APMSUSPEND => Some(PowerEvent::Suspending),
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
            Some(PowerEvent::Resumed)
        }
        _ => None,
    }
}

/// Runs on a thread of Windows: lets no panic out, and always reports success.
unsafe extern "system" fn power_callback(
    context: *const c_void,
    event_type: u32,
    _setting: *const c_void,
) -> u32 {
    let call = catch_unwind(AssertUnwindSafe(|| {
        let Some(event) = parse_power_event(event_type) else {
            return;
        };
        // SAFETY: `context` is the leaked `PowerContext` of `subscribe`, which is never freed.
        let context = unsafe { &*context.cast::<PowerContext>() };
        // The lock is released before the call: a suspend call can last over the whole sleep,
        // and the resume may come on another thread meanwhile.
        let handler = context
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(handler) = handler {
            handler(event);
        }
    }));
    if call.is_err() {
        error!("the sleep and wake-up handler panicked");
    }
    ERROR_SUCCESS.0
}
