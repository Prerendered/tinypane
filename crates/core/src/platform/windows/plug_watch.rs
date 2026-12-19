// Windows telling the Core that the Screen's USB cable was plugged in or pulled out.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::mem::{offset_of, size_of};
use std::panic::{AssertUnwindSafe, catch_unwind};

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_MapCrToWin32Err, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_EVENT_DATA_0_0,
    CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0,
    CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification, CM_Unregister_Notification,
    CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_SUCCESS};
use windows::Win32::System::Ioctl::GUID_DEVINTERFACE_COMPORT;

use crate::types::screen::{PlugEvent, PlugEventHandler};

/// What the callback of Windows gets back: lives from `start` until after the unregistration.
struct WatchContext {
    handler: PlugEventHandler,
    vendor_id: u16,
    product_id: u16,
}

/// Reports the Plug events of one USB serial device until it is dropped.
///
/// Dropping waits for a handler that is running, so never drop it inside the handler or while
/// holding a lock the handler takes.
pub struct PlugWatch {
    registration: HCMNOTIFICATION,
    context: *mut WatchContext,
}

// SAFETY: `registration` is a token that may be passed to `CM_Unregister_Notification` from any
// thread, and `context` is only freed by `drop`, which owns it; the context's handler is
// `Send + Sync`.
unsafe impl Send for PlugWatch {}

impl PlugWatch {
    /// Opens no port and sends nothing; only registers with Windows.
    pub fn start(
        vendor_id: u16,
        product_id: u16,
        handler: PlugEventHandler,
    ) -> io::Result<PlugWatch> {
        let context = Box::into_raw(Box::new(WatchContext {
            handler,
            vendor_id,
            product_id,
        }));
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                    ClassGuid: GUID_DEVINTERFACE_COMPORT,
                },
            },
            ..CM_NOTIFY_FILTER::default()
        };
        let mut registration = HCMNOTIFICATION::default();
        // SAFETY: `filter` and `registration` are valid for the call (Windows copies the filter);
        // `context` is a live allocation that stays valid until `drop` has unregistered, so the
        // callback may use it from now on.
        let code = unsafe {
            CM_Register_Notification(
                &raw const filter,
                Some(context.cast_const().cast::<c_void>()),
                Some(plug_callback),
                &raw mut registration,
            )
        };
        if code != CR_SUCCESS {
            // SAFETY: the registration failed, so Windows holds no copy of `context`; it came from
            // `Box::into_raw` above and is freed once.
            drop(unsafe { Box::from_raw(context) });
            // SAFETY: plain value conversion, no pointers.
            let os_code = unsafe { CM_MapCrToWin32Err(code, ERROR_GEN_FAILURE.0) };
            return Err(io::Error::from_raw_os_error(os_code as i32));
        }
        Ok(PlugWatch {
            registration,
            context,
        })
    }
}

impl Drop for PlugWatch {
    fn drop(&mut self) {
        // SAFETY: `registration` came from a successful `CM_Register_Notification` and is
        // unregistered once; the call returns after a running callback has finished.
        let code = unsafe { CM_Unregister_Notification(self.registration) };
        if code == CR_SUCCESS {
            // SAFETY: unregistered, so no callback runs or will run; `context` came from
            // `Box::into_raw` and is freed once.
            drop(unsafe { Box::from_raw(self.context) });
        }
        // Otherwise Windows may still call back: the context is leaked on purpose.
    }
}

/// `None` unless `device_link` holds the ids as `VID_xxxx&PID_xxxx` and `action` is an arrival
/// (0) or a removal (1).
pub fn parse_plug_event(
    action: i32,
    device_link: &str,
    vendor_id: u16,
    product_id: u16,
) -> Option<PlugEvent> {
    let event = match action {
        a if a == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL.0 => PlugEvent::PluggedIn,
        a if a == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL.0 => PlugEvent::Unplugged,
        _ => return None,
    };
    let wanted = format!("VID_{vendor_id:04X}&PID_{product_id:04X}");
    device_link
        .to_ascii_uppercase()
        .contains(&wanted)
        .then_some(event)
}

/// Runs on a thread of Windows: returns quickly, and lets no panic out.
unsafe extern "system" fn plug_callback(
    _registration: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    event_data: *const CM_NOTIFY_EVENT_DATA,
    event_data_size: u32,
) -> u32 {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `context` is the `WatchContext` of `start`, alive until `drop` has
        // unregistered, and `drop` waits for this callback; `event_data` is what Windows passes
        // for this call, valid for `event_data_size` bytes.
        let link = unsafe { read_device_link(event_data, event_data_size) };
        // SAFETY: as above for `context`; it is only read.
        let context = unsafe { &*context.cast::<WatchContext>() };
        if let Some(event) = link.and_then(|link| {
            parse_plug_event(action.0, &link, context.vendor_id, context.product_id)
        }) {
            (context.handler)(event);
        }
    }));
    ERROR_SUCCESS.0
}

/// The device interface link of an event, read within `size` bytes and up to the first zero.
///
/// # Safety
/// `event_data` is null or valid for reads of `size` bytes.
unsafe fn read_device_link(event_data: *const CM_NOTIFY_EVENT_DATA, size: u32) -> Option<String> {
    if event_data.is_null() {
        return None;
    }
    let link_offset =
        offset_of!(CM_NOTIFY_EVENT_DATA, u) + offset_of!(CM_NOTIFY_EVENT_DATA_0_0, SymbolicLink);
    let size = usize::try_from(size).ok()?;
    if size < link_offset {
        return None;
    }
    // SAFETY: the type field lies within the first `link_offset` bytes, which `size` covers.
    let filter_type = unsafe { (*event_data).FilterType };
    if filter_type != CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE {
        return None;
    }
    let first = event_data
        .cast::<u8>()
        .wrapping_add(link_offset)
        .cast::<u16>();
    let mut units = Vec::new();
    for index in 0..(size - link_offset) / size_of::<u16>() {
        // SAFETY: `index` is below the number of whole u16 that fit in the `size` bytes; the
        // read is unaligned-safe, as Windows does not promise alignment of the text.
        let unit = unsafe { first.add(index).read_unaligned() };
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    Some(String::from_utf16_lossy(&units))
}
