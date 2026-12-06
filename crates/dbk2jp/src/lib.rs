//! dbk2jp: drive a BSL/SeaCAD DBK2JP galvo laser controller directly over USB.
//!
//! ```no_run
//! use dbk2jp::{Board, Job, Speed, PathOpts};
//!
//! let mut job = Job::new(Board::open(0)?, "co2", None)?;
//! job.ensure_unlocked(2);
//! job.configure(Some(20.0), Some(50.0), None, None, None, None)?;
//! job.begin((0x4000, 0x8000), 200)?;
//! job.path(&[(0x4000, 0x8000), (0xC000, 0x8000)], None,
//!          Speed::MmPerSec(600.0), PathOpts::default())?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! THE RULE THAT MATTERS: session/control commands go on EP 0x06; anything that
//! configures a job goes inline in the EP 0x02 batch ahead of the vectors. The
//! board ACKs parameter commands sent on EP 0x06 and then silently ignores them.
//!
//! The upstream CtrlBSL repository (<https://github.com/gamerpaddy/CtrlBSL>)
//! has the full API notes and the protocol write-up; they are not vendored here.

pub mod config;
pub mod field;
pub mod job;
pub mod laser;
pub mod machine;
pub mod profile;
pub mod protocol;
pub mod unlock;
pub mod usb;

#[cfg(windows)]
mod backend_win;
#[cfg(feature = "libusb")]
mod backend_libusb;


pub use field::Field;
pub use job::{Emitted, Job, Limits, PathOpts, Speed, WiggleLoad, MAX_SEGS, SEG_MIN, SEG_TIME};
pub use laser::{Laser, Power};
pub use config::MachineConfig;
pub use machine::{Machine, MarkParams, MarkProgress, MarkReport, MAX_VECTOR_US};
pub use protocol::{cmd, parse, set_power_0210, set_power_raw};
pub use usb::{Board, BoardError, Transport, VID, PID};

/// Backends tried by `Board::open`, in order.
pub fn backend_order() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["libusb", "cyusb3"]
    }
    #[cfg(not(windows))]
    {
        &["libusb"]
    }
}

/// Text for `BoardError::NotFound` after every backend failed to open.
pub(crate) fn open_failure_message(errors: &[&str]) -> String {
    let mut msg = format!("tried {}", errors.join("; "));
    #[cfg(windows)]
    msg.push_str(
        ". Bind the board (USB 04B4:1004, SEA-LASER) to WinUSB with Zadig, \
         or keep the vendor driver for the CYUSB3 path.",
    );
    msg
}

/// Backend dispatch: one place that knows which transports this platform uses.
pub(crate) mod backend {
    #[allow(unused_imports)]
    use crate::usb::{BoardError, Result, Transport};

    pub fn open(path: Option<&str>, index: usize) -> Result<Box<dyn Transport>> {
        let mut errors: Vec<String> = Vec::new();
        for name in crate::backend_order() {
            let attempt: Result<Box<dyn Transport>> = match *name {
                #[cfg(feature = "libusb")]
                "libusb" => crate::backend_libusb::LibusbTransport::open(path, index)
                    .map(|t| Box::new(t) as Box<dyn Transport>),
                #[cfg(windows)]
                "cyusb3" => crate::backend_win::WinTransport::open(path, index)
                    .map(|t| Box::new(t) as Box<dyn Transport>),
                _ => Err(BoardError::Unsupported("backend not compiled in".into())),
            };
            match attempt {
                Ok(t) => return Ok(t),
                Err(e) => errors.push(format!("{}: {}", name, e)),
            }
        }
        let refs: Vec<&str> = errors.iter().map(|s| s.as_str()).collect();
        Err(BoardError::NotFound(crate::open_failure_message(&refs)))
    }

    pub fn find_devices(any_vidpid: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let _ = any_vidpid;
        #[cfg(feature = "libusb")]
        out.extend(crate::backend_libusb::find_devices(any_vidpid));
        #[cfg(windows)]
        out.extend(crate::backend_win::find_devices(any_vidpid));
        out
    }
}

/// Every DBK2JP on this machine, as backend-specific path strings.
pub fn find_devices(any_vidpid: bool) -> Vec<String> {
    backend::find_devices(any_vidpid)
}

#[cfg(test)]
mod backend_tests {
    use super::*;

    #[test]
    fn windows_tries_libusb_first() {
        #[cfg(windows)]
        assert_eq!(backend_order(), &["libusb", "cyusb3"]);
        #[cfg(unix)]
        assert_eq!(backend_order(), &["libusb"]);
    }

    #[test]
    fn open_failure_names_zadig_on_windows() {
        let msg = open_failure_message(&["libusb: not found", "cyusb3: not found"]);
        #[cfg(windows)]
        assert!(msg.contains("Zadig") && msg.contains("WinUSB"));
        assert!(msg.contains("libusb: not found"));
    }
}
