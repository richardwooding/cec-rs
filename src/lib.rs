//! A small HDMI-CEC playback device for Linux, with no libcec. It talks to
//! the kernel's CEC framework through `/dev/cecN` with ioctls, so it works
//! with any adapter that has a kernel driver: the Raspberry Pi's HDMI ports,
//! many other single-board computers, and Pulse-Eight USB adapters
//! (`pulse8-cec`).
//!
//! A [`Device`] claims a playback logical address and handles the messages a
//! media player needs:
//!
//! - remote-control keys from the TV, as press and release events;
//! - One Touch Play: wake the TV and switch it to this input;
//! - standby: put the TV to sleep, and learn when the TV goes to standby;
//! - active source: learn when the TV switches to or away from this input;
//! - volume: send Volume Up, Volume Down and Mute to the audio system, or to
//!   the TV when there is none ([`Device::volume_up`], [`VolumeTarget`]);
//! - the OSD name the TV shows for the device, power status and menu status
//!   queries;
//! - TV brands: Samsung, Toshiba, Philips, LG and Panasonic remote-key and
//!   handshake quirks, following libcec ([`Device::tv_vendor_id`],
//!   [`Options::match_tv_vendor`]). Only Samsung has been tried on a real
//!   TV (with the Go library); the others are tested against vivid.
//!
//! [`read_phys_addr`] tells which HDMI port the TV is on without claiming
//! anything.
//!
//! It is not a full libcec replacement: there is no recording or tuner
//! support and no device discovery, and audio-system support stops at the
//! volume keys (no System Audio Control, no volume level).
//!
//! ```no_run
//! use std::sync::mpsc;
//! use cec_playback::{Adapter, Device, Event, Options, StopToken};
//!
//! let adapter = Adapter::open("/dev/cec0", "Living room")?;
//! let (tx, rx) = mpsc::sync_channel(32);
//! let opts = Options::default().with_wake_tv(true);
//! let device = Device::new(adapter, opts, tx);
//! std::thread::spawn(move || device.run(&StopToken::new()));
//! for ev in rx {
//!     match ev {
//!         Event::Key { key, pressed: true } => println!("pressed {key}"),
//!         Event::Standby => println!("the TV went to standby"),
//!         _ => {}
//!     }
//! }
//! # Ok::<(), cec_playback::Error>(())
//! ```
//!
//! The protocol logic ([`Device`]) is OS-independent and talks to a
//! [`Transport`]. On platforms other than Linux, [`Adapter::open`] and
//! [`read_phys_addr`] return [`Error::Unsupported`]; the message types and `Device` (with your own
//! `Transport`) still work, e.g. in tests.
//!
//! # Features
//!
//! - `tokio`: `Device::<Adapter>::run_async`, which waits on the device with
//!   tokio's `AsyncFd` instead of a thread, and [`EventSink`] for tokio's
//!   mpsc senders.
//! - `abi`: the [`abi`] module, the crate's mirror of the kernel's CEC uAPI
//!   (structs, constants and ioctl request numbers), for test benches and
//!   tools that drive `/dev/cecN` directly. Off by default.
//!
//! # Logging
//!
//! The crate logs through the [`log`](https://docs.rs/log) facade: adapter
//! state changes at `info`, dropped events at `warn`, failed transmissions
//! at `debug`.
#![warn(missing_docs)]

mod code_enum;
mod device;
mod error;
mod keys;
mod message;
mod sys;
mod vendor;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod other;
#[cfg(all(test, target_os = "linux"))]
mod vivid_tests;

/// A low-level mirror of the Linux CEC uAPI (`include/uapi/linux/cec.h`):
/// the `#[repr(C)]` structs, the constants this crate uses (plus the TV
/// ones a test bench needs) and the ioctl request numbers, as the crate's
/// own [`Adapter`] uses them. Also `struct v4l2_control` and
/// `VIDIOC_S_CTRL`, with which a test bench hotplugs the `vivid` driver's
/// emulated HDMI link.
///
/// Requires the `abi` feature. It is for code that has to talk to
/// `/dev/cecN` itself, such as a TV emulator in an integration test; a
/// media player wants [`Device`] instead.
///
/// # Stability
///
/// The definitions follow the kernel ABI, not this crate's API: a field or
/// constant may be added when the kernel adds one, and names are the
/// kernel's (structs in Rust case: `struct cec_msg` is [`abi::CecMsg`]).
/// The C payload union of `struct cec_event` is its `raw` member, decoded
/// by [`abi::CecEvent::state_change`] and [`abi::CecEvent::lost_msgs`].
///
/// The structs are plain data and build on every platform; only issuing
/// the ioctls (e.g. with `libc::ioctl(fd, req as _, &mut arg)`) is
/// Linux-only. The request numbers are computed for the target's ioctl
/// encoding (asm-generic, or the powerpc, mips and sparc variants).
///
/// ```
/// use cec_playback::abi::{CecMsg, CEC_TRANSMIT};
///
/// let mut msg = CecMsg { len: 2, ..CecMsg::default() };
/// msg.msg[..2].copy_from_slice(&[0x40, 0x04]); // <Image View On> to the TV
/// # let _ = (msg, CEC_TRANSMIT);
/// ```
#[cfg(feature = "abi")]
pub mod abi {
    pub use crate::sys::*;
}

pub use device::{
    Device, Event, EventSink, FnSink, Options, Received, State, StopToken, Transport, VolumeTarget,
    MAX_OSD_NAME_LEN, POLL_INTERVAL,
};
pub use error::Error;
pub use keys::Key;
#[cfg(target_os = "linux")]
pub use linux::Adapter;
pub use message::{
    AbortReason, LogicalAddr, MenuState, Message, Opcode, PhysAddr, PowerStatus, MAX_MESSAGE_LEN,
};
#[cfg(not(target_os = "linux"))]
pub use other::Adapter;
pub use vendor::{VENDOR_LG, VENDOR_PANASONIC, VENDOR_PHILIPS, VENDOR_SAMSUNG, VENDOR_TOSHIBA};

/// Reads the physical address of a CEC device node (e.g. `/dev/cec0`)
/// without opening it as an [`Adapter`]: nothing is claimed, nothing is
/// sent on the bus and the device's mode is left alone. It opens the node
/// read-only, issues `CEC_ADAP_G_PHYS_ADDR` and closes it again.
///
/// The address is [`PhysAddr::INVALID`] (`f.f.f.f`) when no TV is
/// connected to that HDMI port, so on a board with several ports (a
/// Raspberry Pi 4 has `/dev/cec0` and `/dev/cec1`) it tells which one the
/// TV is on:
///
/// ```no_run
/// use cec_playback::{read_phys_addr, PhysAddr};
///
/// for entry in std::fs::read_dir("/dev")? {
///     let path = entry?.path();
///     let is_cec = path
///         .file_name()
///         .and_then(|n| n.to_str())
///         .is_some_and(|n| n.starts_with("cec"));
///     if !is_cec {
///         continue;
///     }
///     if let Ok(pa) = read_phys_addr(&path) {
///         if pa != PhysAddr::INVALID {
///             println!("the TV is on {} at {pa}", path.display());
///         }
///     }
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
///
/// # Errors
///
/// - [`Error::Io`] with context `"open"` if the node can't be opened (the
///   source carries the errno, e.g. `ENOENT` or `EACCES`), as with
///   [`Adapter::open`];
/// - [`Error::Io`] with context `"read physical address"` if the ioctl
///   fails (e.g. the node isn't a CEC device);
/// - [`Error::Unsupported`] on platforms other than Linux.
pub fn read_phys_addr(path: impl AsRef<std::path::Path>) -> Result<PhysAddr, Error> {
    #[cfg(target_os = "linux")]
    {
        linux::read_phys_addr(path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        other::read_phys_addr(path)
    }
}
