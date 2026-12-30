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
//! - the OSD name the TV shows for the device, power status and menu status
//!   queries.
//!
//! It is not a full libcec replacement: there is no recording, tuner or
//! audio-system support, and no device discovery.
//!
//! ```no_run
//! use std::sync::mpsc;
//! use cec_playback::{Adapter, Device, Event, Options, StopToken};
//!
//! let adapter = Adapter::open("/dev/cec0", "Living room")?;
//! let (tx, rx) = mpsc::sync_channel(32);
//! let opts = Options { osd_name: "Living room".into(), wake_tv: true };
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
//! [`Transport`]. On platforms other than Linux, [`Adapter::open`] returns
//! [`Error::Unsupported`]; the message types and `Device` (with your own
//! `Transport`) still work, e.g. in tests.
//!
//! # Features
//!
//! - `tokio`: `Device::<Adapter>::run_async`, which waits on the device with
//!   tokio's `AsyncFd` instead of a thread, and [`EventSink`] for tokio's
//!   mpsc senders.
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

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod other;
#[cfg(all(test, target_os = "linux"))]
mod vivid_tests;

pub use device::{
    Device, Event, EventSink, FnSink, Options, Received, State, StopToken, Transport,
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
