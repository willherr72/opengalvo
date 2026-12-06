//! USB plug/unplug notifications for one VID:PID, so the app learns that the
//! laser left the bus without polling it.
//!
//! Windows: `CM_Register_Notification` on the USB device interface class
//! (GUID_DEVINTERFACE_USB_DEVICE). The hub driver registers that interface for
//! every USB device whatever its function driver (WinUSB here), and the
//! callback runs on a system thread pool, so no window or message loop is
//! needed. Declared inline, like the driver's own Windows FFI.
//!
//! Elsewhere `watch` returns an error and the caller keeps polling.

/// Watches until dropped.
pub struct UsbWatch {
    #[cfg(windows)]
    _inner: imp::Registration,
}

/// Call `f(removed)` whenever a device with this VID:PID arrives or leaves.
pub fn watch(vid: u16, pid: u16, f: impl Fn(bool) + Send + Sync + 'static) -> Result<UsbWatch, String> {
    #[cfg(windows)]
    {
        imp::register(needle(vid, pid), Box::new(f)).map(|r| UsbWatch { _inner: r })
    }
    #[cfg(not(windows))]
    {
        let _ = (vid, pid, f);
        Err("USB change notifications are not implemented on this platform".into())
    }
}

/// What a device path contains for this VID:PID, lower case
/// (`\\?\USB#VID_04B4&PID_1004#...`).
fn needle(vid: u16, pid: u16) -> String {
    format!("vid_{vid:04x}&pid_{pid:04x}")
}

/// True when a device interface path belongs to the VID:PID `needle`.
fn matches(path: &str, needle: &str) -> bool {
    path.to_ascii_lowercase().contains(needle)
}

#[cfg(windows)]
mod imp {
    #![allow(non_snake_case)]
    use std::ffi::c_void;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }

    /// {A5DCBF10-6530-11D2-901F-00C04FB951ED}
    const GUID_DEVINTERFACE_USB_DEVICE: Guid =
        Guid { d1: 0xA5DC_BF10, d2: 0x6530, d3: 0x11D2, d4: [0x90, 0x1F, 0x00, 0xC0, 0x4F, 0xB9, 0x51, 0xED] };

    const MAX_DEVICE_ID_LEN: usize = 200;
    const CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE: i32 = 0;
    const CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL: i32 = 0;
    const CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL: i32 = 1;
    const CR_SUCCESS: u32 = 0;
    /// Offset of `u.DeviceInterface.SymbolicLink` in CM_NOTIFY_EVENT_DATA:
    /// FilterType (4) + Reserved (4) + ClassGuid (16).
    pub(super) const LINK_OFFSET: usize = 24;

    #[repr(C)]
    #[derive(Clone, Copy)]
    union FilterU {
        class_guid: Guid,
        handle: isize,
        instance_id: [u16; MAX_DEVICE_ID_LEN],
    }

    /// CM_NOTIFY_FILTER (416 bytes on 64-bit Windows).
    #[repr(C)]
    pub(super) struct Filter {
        cb_size: u32,
        flags: u32,
        filter_type: i32,
        reserved: u32,
        u: FilterU,
    }

    type Callback = unsafe extern "system" fn(notify: isize, ctx: *mut c_void, action: i32, data: *const u8, size: u32) -> u32;

    #[link(name = "cfgmgr32")]
    extern "system" {
        fn CM_Register_Notification(filter: *const Filter, ctx: *mut c_void, cb: Callback, out: *mut isize) -> u32;
        fn CM_Unregister_Notification(h: isize) -> u32;
    }

    struct Ctx {
        needle: String,
        f: Box<dyn Fn(bool) + Send + Sync>,
    }

    pub(super) struct Registration {
        h: isize,
        ctx: *mut Ctx,
    }

    // The context is only read (from the callback) until Drop frees it after
    // unregistering, which waits for callbacks in flight.
    unsafe impl Send for Registration {}
    unsafe impl Sync for Registration {}

    impl Drop for Registration {
        fn drop(&mut self) {
            unsafe {
                CM_Unregister_Notification(self.h);
                drop(Box::from_raw(self.ctx));
            }
        }
    }

    pub(super) fn register(needle: String, f: Box<dyn Fn(bool) + Send + Sync>) -> Result<Registration, String> {
        let filter = Filter {
            cb_size: std::mem::size_of::<Filter>() as u32,
            flags: 0,
            filter_type: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            reserved: 0,
            u: FilterU { class_guid: GUID_DEVINTERFACE_USB_DEVICE },
        };
        let ctx = Box::into_raw(Box::new(Ctx { needle, f }));
        let mut h: isize = 0;
        let cr = unsafe { CM_Register_Notification(&filter, ctx as *mut c_void, on_event, &mut h) };
        if cr != CR_SUCCESS {
            unsafe { drop(Box::from_raw(ctx)) };
            return Err(format!("CM_Register_Notification failed (CONFIGRET {cr})"));
        }
        Ok(Registration { h, ctx })
    }

    /// The NUL-terminated UTF-16 symbolic link of a device-interface event.
    pub(super) unsafe fn symbolic_link(data: *const u8, size: u32) -> String {
        let size = size as usize;
        if data.is_null() || size <= LINK_OFFSET {
            return String::new();
        }
        let n = (size - LINK_OFFSET) / 2;
        let mut w = Vec::with_capacity(n);
        for i in 0..n {
            let c = std::ptr::read_unaligned(data.add(LINK_OFFSET + 2 * i) as *const u16);
            if c == 0 {
                break;
            }
            w.push(c);
        }
        String::from_utf16_lossy(&w)
    }

    unsafe extern "system" fn on_event(_h: isize, ctx: *mut c_void, action: i32, data: *const u8, size: u32) -> u32 {
        // Never unwind into the OS.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let removed = match action {
                CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => false,
                CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => true,
                _ => return,
            };
            if ctx.is_null() {
                return;
            }
            let ctx = &*(ctx as *const Ctx);
            if super::matches(&symbolic_link(data, size), &ctx.needle) {
                (ctx.f)(removed);
            }
        }));
        0 // ERROR_SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_board_path_only() {
        let n = needle(0x04B4, 0x1004);
        assert!(matches(r"\\?\USB#VID_04B4&PID_1004#5&2a1f&0&3#{a5dcbf10-6530-11d2-901f-00c04fb951ed}", &n));
        assert!(!matches(r"\\?\USB#VID_046D&PID_C52B#6&1#{a5dcbf10-6530-11d2-901f-00c04fb951ed}", &n));
        assert!(!matches(r"\\?\USB#VID_04B4&PID_1003#x", &n));
    }

    #[cfg(windows)]
    #[test]
    fn filter_layout_matches_the_sdk() {
        assert_eq!(std::mem::size_of::<imp::Filter>(), 416);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_symbolic_link_from_event_data() {
        let link = r"\\?\USB#VID_04B4&PID_1004#abc";
        let mut buf = vec![0u8; imp::LINK_OFFSET];
        for c in link.encode_utf16().chain([0u16, 0x41]) {
            buf.extend(c.to_le_bytes());
        }
        let got = unsafe { imp::symbolic_link(buf.as_ptr(), buf.len() as u32) };
        assert_eq!(got, link);
        assert_eq!(unsafe { imp::symbolic_link(buf.as_ptr(), 10) }, "");
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_unregisters_with_windows() {
        let w = watch(0x04B4, 0x1004, |_| {}).expect("CM_Register_Notification");
        drop(w);
    }
}
