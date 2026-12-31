//! Kernel ABI from `include/uapi/linux/cec.h`, plus the one V4L2 control
//! ioctl that test benches use to hotplug vivid's emulated HDMI link.
//!
//! Plain data, compiled on every platform so the layout tests run anywhere;
//! only the Linux adapter uses it. With the `abi` feature it is public as
//! [`crate::abi`]; without it, everything here is crate-private.
#![cfg_attr(not(feature = "abi"), allow(dead_code))]

use std::mem::size_of;

/// The largest CEC message, in bytes (`CEC_MAX_MSG_SIZE`).
pub const CEC_MAX_MSG_SIZE: usize = 16;

/// `struct cec_msg`: a message to transmit (`CEC_TRANSMIT`) or one received
/// (`CEC_RECEIVE`), with its status.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecMsg {
    /// Timestamp of the end of transmission, in ns (`CLOCK_MONOTONIC`).
    pub tx_ts: u64,
    /// Timestamp of the end of reception, in ns (`CLOCK_MONOTONIC`).
    pub rx_ts: u64,
    /// Length of `msg` in bytes, header included.
    pub len: u32,
    /// With `reply` set, how long to wait for it, in ms (0: 1000 ms).
    pub timeout: u32,
    /// Set by the kernel: a sequence number for this transmit.
    pub sequence: u32,
    /// `CEC_MSG_FL_*` flags.
    pub flags: u32,
    /// The message: header byte (initiator and destination), opcode,
    /// operands.
    pub msg: [u8; CEC_MAX_MSG_SIZE],
    /// If non-zero, the opcode of the reply to wait for.
    pub reply: u8,
    /// `CEC_RX_STATUS_*` flags of a received message.
    pub rx_status: u8,
    /// `CEC_TX_STATUS_*` flags of a transmitted message.
    pub tx_status: u8,
    /// Arbitration-lost count of the transmit.
    pub tx_arb_lost_cnt: u8,
    /// NACK count of the transmit.
    pub tx_nack_cnt: u8,
    /// Low-drive count of the transmit.
    pub tx_low_drive_cnt: u8,
    /// Error count of the transmit.
    pub tx_error_cnt: u8,
    // One byte of tail padding follows (8-byte alignment), added by repr(C).
}

impl CecMsg {
    /// Whether this is the result of one of our own transmits rather than
    /// a message from the bus. On a non-blocking fd the kernel queues the
    /// outcome of every `CEC_TRANSMIT` for `CEC_RECEIVE` too, with
    /// `tx_status` set and `rx_status` zero. (A reply to a transmit that
    /// set `reply` has `rx_status` set, so it is not one of these.)
    pub fn is_transmit_result(&self) -> bool {
        self.tx_status != 0 && self.rx_status == 0
    }
}

/// `struct cec_log_addrs`: the logical addresses to claim
/// (`CEC_ADAP_S_LOG_ADDRS`) or claimed (`CEC_ADAP_G_LOG_ADDRS`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecLogAddrs {
    /// The claimed logical addresses (`CEC_LOG_ADDR_INVALID` if not
    /// claimed).
    pub log_addr: [u8; 4],
    /// Bitmask of the claimed logical addresses.
    pub log_addr_mask: u16,
    /// `CEC_OP_CEC_VERSION_*`.
    pub cec_version: u8,
    /// How many logical addresses to claim (0 unconfigures the adapter).
    pub num_log_addrs: u8,
    /// Vendor ID, or `CEC_VENDOR_ID_NONE`.
    pub vendor_id: u32,
    /// `CEC_LOG_ADDRS_FL_*` flags.
    pub flags: u32,
    /// The OSD name, NUL-padded (at most 14 bytes and a NUL).
    pub osd_name: [u8; 15],
    /// `CEC_OP_PRIM_DEVTYPE_*`, per logical address.
    pub primary_device_type: [u8; 4],
    /// `CEC_LOG_ADDR_TYPE_*`, per logical address.
    pub log_addr_type: [u8; 4],
    /// `CEC_OP_ALL_DEVTYPE_*` bits (CEC 2.0), per logical address.
    pub all_device_types: [u8; 4],
    /// Features and RC profile (CEC 2.0), per logical address.
    pub features: [[u8; 12]; 4],
    // One byte of tail padding follows (4-byte alignment), added by repr(C).
}

/// `struct cec_event_state_change`: the payload of a
/// `CEC_EVENT_STATE_CHANGE` event.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecEventStateChange {
    /// The adapter's physical address (`0xffff`: none, i.e. unplugged).
    pub phys_addr: u16,
    /// Bitmask of the claimed logical addresses.
    pub log_addr_mask: u16,
    /// Whether the adapter has connector info (kernel 5.5 and later).
    pub have_conn_info: u16,
}

/// `struct cec_event_lost_msgs`: the payload of a `CEC_EVENT_LOST_MSGS`
/// event.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecEventLostMsgs {
    /// How many messages were lost.
    pub lost_msgs: u32,
}

/// `struct cec_event` (`CEC_DQEVENT`). The C payload union is the `raw`
/// member; [`state_change`](CecEvent::state_change) and
/// [`lost_msgs`](CecEvent::lost_msgs) decode it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecEvent {
    /// Timestamp, in ns (`CLOCK_MONOTONIC`).
    pub ts: u64,
    /// `CEC_EVENT_*`.
    pub event: u32,
    /// `CEC_EVENT_FL_*` flags.
    pub flags: u32,
    /// The payload union (`state_change`, `lost_msgs`, ...), undecoded.
    pub raw: [u32; 16],
}

impl CecEvent {
    /// The payload as `state_change`, meaningful when `event` is
    /// `CEC_EVENT_STATE_CHANGE`.
    pub fn state_change(&self) -> CecEventStateChange {
        let b0 = self.raw[0].to_ne_bytes();
        let b1 = self.raw[1].to_ne_bytes();
        CecEventStateChange {
            phys_addr: u16::from_ne_bytes([b0[0], b0[1]]),
            log_addr_mask: u16::from_ne_bytes([b0[2], b0[3]]),
            have_conn_info: u16::from_ne_bytes([b1[0], b1[1]]),
        }
    }

    /// The payload as `lost_msgs`, meaningful when `event` is
    /// `CEC_EVENT_LOST_MSGS`.
    pub fn lost_msgs(&self) -> CecEventLostMsgs {
        CecEventLostMsgs {
            lost_msgs: self.raw[0],
        }
    }
}

/// `struct v4l2_control` (`include/uapi/linux/videodev2.h`), for
/// [`VIDIOC_S_CTRL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct V4l2Control {
    /// The control ID.
    pub id: u32,
    /// The value.
    pub value: i32,
}

const _: () = assert!(size_of::<CecMsg>() == 56);
const _: () = assert!(size_of::<CecLogAddrs>() == 92);
const _: () = assert!(size_of::<CecEvent>() == 80);
const _: () = assert!(size_of::<CecEventStateChange>() == 6);
const _: () = assert!(size_of::<CecEventLostMsgs>() == 4);
const _: () = assert!(size_of::<CecEventStateChange>() <= size_of::<[u32; 16]>());
const _: () = assert!(size_of::<V4l2Control>() == 8);

/// `CEC_MODE_INITIATOR` for `CEC_S_MODE`: this fd may transmit.
pub const CEC_MODE_INITIATOR: u32 = 0x1;
/// `CEC_MODE_FOLLOWER` for `CEC_S_MODE`: this fd receives messages.
pub const CEC_MODE_FOLLOWER: u32 = 0x1 << 4;

/// `CEC_LOG_ADDR_TYPE_TV`
pub const CEC_LOG_ADDR_TYPE_TV: u8 = 0;
/// `CEC_LOG_ADDR_TYPE_PLAYBACK`
pub const CEC_LOG_ADDR_TYPE_PLAYBACK: u8 = 3;
/// `CEC_LOG_ADDR_TYPE_AUDIOSYSTEM`
pub const CEC_LOG_ADDR_TYPE_AUDIOSYSTEM: u8 = 4;
/// `CEC_OP_PRIM_DEVTYPE_TV`
pub const CEC_OP_PRIM_DEVTYPE_TV: u8 = 0;
/// `CEC_OP_PRIM_DEVTYPE_PLAYBACK`
pub const CEC_OP_PRIM_DEVTYPE_PLAYBACK: u8 = 4;
/// `CEC_OP_PRIM_DEVTYPE_AUDIOSYSTEM`
pub const CEC_OP_PRIM_DEVTYPE_AUDIOSYSTEM: u8 = 5;
/// `CEC_OP_ALL_DEVTYPE_TV`
pub const CEC_OP_ALL_DEVTYPE_TV: u8 = 0x80;
/// `CEC_OP_ALL_DEVTYPE_PLAYBACK`
pub const CEC_OP_ALL_DEVTYPE_PLAYBACK: u8 = 0x10;
/// `CEC_OP_ALL_DEVTYPE_AUDIOSYSTEM`
pub const CEC_OP_ALL_DEVTYPE_AUDIOSYSTEM: u8 = 0x08;
/// `CEC_OP_CEC_VERSION_1_4`
pub const CEC_OP_CEC_VERSION_1_4: u8 = 5;
/// `CEC_VENDOR_ID_NONE`
pub const CEC_VENDOR_ID_NONE: u32 = 0xffff_ffff;
/// `CEC_LOG_ADDRS_FL_ALLOW_UNREG_FALLBACK`: fall back to the Unregistered
/// address if no other is free.
pub const CEC_LOG_ADDRS_FL_ALLOW_UNREG_FALLBACK: u32 = 1 << 0;
/// `CEC_LOG_ADDR_INVALID`: no logical address.
pub const CEC_LOG_ADDR_INVALID: u8 = 0xff;
/// `CEC_PHYS_ADDR_INVALID`: no physical address (not connected).
pub const CEC_PHYS_ADDR_INVALID: u16 = 0xffff;

/// `CEC_TX_STATUS_OK`
pub const CEC_TX_STATUS_OK: u8 = 1 << 0;
/// `CEC_TX_STATUS_ARB_LOST`
pub const CEC_TX_STATUS_ARB_LOST: u8 = 1 << 1;
/// `CEC_TX_STATUS_NACK`
pub const CEC_TX_STATUS_NACK: u8 = 1 << 2;
/// `CEC_TX_STATUS_LOW_DRIVE`
pub const CEC_TX_STATUS_LOW_DRIVE: u8 = 1 << 3;
/// `CEC_TX_STATUS_ERROR`
pub const CEC_TX_STATUS_ERROR: u8 = 1 << 4;
/// `CEC_TX_STATUS_MAX_RETRIES`
pub const CEC_TX_STATUS_MAX_RETRIES: u8 = 1 << 5;
/// `CEC_TX_STATUS_ABORTED`
pub const CEC_TX_STATUS_ABORTED: u8 = 1 << 6;
/// `CEC_TX_STATUS_TIMEOUT`
pub const CEC_TX_STATUS_TIMEOUT: u8 = 1 << 7;

/// `CEC_RX_STATUS_OK`
pub const CEC_RX_STATUS_OK: u8 = 1 << 0;
/// `CEC_RX_STATUS_TIMEOUT`
pub const CEC_RX_STATUS_TIMEOUT: u8 = 1 << 1;
/// `CEC_RX_STATUS_FEATURE_ABORT`
pub const CEC_RX_STATUS_FEATURE_ABORT: u8 = 1 << 2;
/// `CEC_RX_STATUS_ABORTED`
pub const CEC_RX_STATUS_ABORTED: u8 = 1 << 3;

/// `CEC_EVENT_STATE_CHANGE`: the physical or logical addresses changed.
pub const CEC_EVENT_STATE_CHANGE: u32 = 1;
/// `CEC_EVENT_LOST_MSGS`: received messages were dropped.
pub const CEC_EVENT_LOST_MSGS: u32 = 2;

// ioctl request encoding (include/uapi/asm-generic/ioctl.h and the arch
// overrides for powerpc, mips and sparc).
#[cfg(any(
    target_arch = "powerpc",
    target_arch = "powerpc64",
    target_arch = "mips",
    target_arch = "mips64",
    target_arch = "sparc",
    target_arch = "sparc64"
))]
mod dir {
    pub const WRITE: u32 = 4;
    pub const READ: u32 = 2;
    pub const SIZE_BITS: u32 = 13;
}
#[cfg(not(any(
    target_arch = "powerpc",
    target_arch = "powerpc64",
    target_arch = "mips",
    target_arch = "mips64",
    target_arch = "sparc",
    target_arch = "sparc64"
)))]
mod dir {
    pub const WRITE: u32 = 1;
    pub const READ: u32 = 2;
    pub const SIZE_BITS: u32 = 14;
}

/// `_IOC(dir, ty, nr, size)`.
const fn ioc_typed(dir: u32, ty: u8, nr: u32, size: usize) -> u32 {
    const NR_SHIFT: u32 = 0;
    const TYPE_SHIFT: u32 = 8;
    const SIZE_SHIFT: u32 = 16;
    const DIR_SHIFT: u32 = SIZE_SHIFT + dir::SIZE_BITS;
    assert!(size < (1 << dir::SIZE_BITS));
    (dir << DIR_SHIFT)
        | ((ty as u32) << TYPE_SHIFT)
        | (nr << NR_SHIFT)
        | ((size as u32) << SIZE_SHIFT)
}

const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
    ioc_typed(dir, b'a', nr, size)
}

const R: u32 = dir::READ;
const W: u32 = dir::WRITE;

// The request numbers are `u32`: pass them to `libc::ioctl` with `as _`,
// since its request type differs between C libraries (c_ulong on glibc,
// c_int on musl).

/// `CEC_ADAP_G_PHYS_ADDR`: get the physical address (a `__u16`).
pub const CEC_ADAP_G_PHYS_ADDR: u32 = ioc(R, 1, size_of::<u16>());
/// `CEC_ADAP_G_LOG_ADDRS`: get the logical addresses ([`CecLogAddrs`]).
pub const CEC_ADAP_G_LOG_ADDRS: u32 = ioc(R, 3, size_of::<CecLogAddrs>());
/// `CEC_ADAP_S_LOG_ADDRS`: claim logical addresses ([`CecLogAddrs`]).
pub const CEC_ADAP_S_LOG_ADDRS: u32 = ioc(R | W, 4, size_of::<CecLogAddrs>());
/// `CEC_TRANSMIT`: send a message ([`CecMsg`]).
pub const CEC_TRANSMIT: u32 = ioc(R | W, 5, size_of::<CecMsg>());
/// `CEC_RECEIVE`: receive a message ([`CecMsg`]).
pub const CEC_RECEIVE: u32 = ioc(R | W, 6, size_of::<CecMsg>());
/// `CEC_DQEVENT`: dequeue an event ([`CecEvent`]).
pub const CEC_DQEVENT: u32 = ioc(R | W, 7, size_of::<CecEvent>());
/// `CEC_S_MODE`: set the initiator and follower mode (a `__u32`).
pub const CEC_S_MODE: u32 = ioc(W, 9, size_of::<u32>());
/// `VIDIOC_S_CTRL`: set a V4L2 control ([`V4l2Control`]) on a video node.
/// Test benches use it to connect and disconnect vivid's emulated HDMI
/// link (its `..._is_connected_to` controls), which raises hotplug events
/// on the CEC adapters.
pub const VIDIOC_S_CTRL: u32 = ioc_typed(R | W, b'V', 28, size_of::<V4l2Control>());

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::align_of;

    // `std::mem::offset_of!` needs Rust 1.77; this works on the MSRV.
    macro_rules! offset_of {
        ($t:ty, $f:ident) => {{
            let v = <$t>::default();
            std::ptr::addr_of!(v.$f) as usize - std::ptr::addr_of!(v) as usize
        }};
    }

    #[test]
    fn struct_sizes() {
        assert_eq!(size_of::<CecMsg>(), 56);
        assert_eq!(size_of::<CecLogAddrs>(), 92);
        assert_eq!(size_of::<CecEvent>(), 80);
        assert_eq!(align_of::<CecLogAddrs>(), 4);
        assert_eq!(size_of::<CecEventStateChange>(), 6);
        assert_eq!(size_of::<CecEventLostMsgs>(), 4);
        assert_eq!(size_of::<V4l2Control>(), 8);
    }

    #[test]
    fn field_offsets() {
        assert_eq!(offset_of!(CecMsg, len), 16);
        assert_eq!(offset_of!(CecMsg, flags), 28);
        assert_eq!(offset_of!(CecMsg, msg), 32);
        assert_eq!(offset_of!(CecMsg, reply), 48);
        assert_eq!(offset_of!(CecMsg, tx_error_cnt), 54);

        assert_eq!(offset_of!(CecLogAddrs, log_addr_mask), 4);
        assert_eq!(offset_of!(CecLogAddrs, num_log_addrs), 7);
        assert_eq!(offset_of!(CecLogAddrs, vendor_id), 8);
        assert_eq!(offset_of!(CecLogAddrs, osd_name), 16);
        assert_eq!(offset_of!(CecLogAddrs, primary_device_type), 31);
        assert_eq!(offset_of!(CecLogAddrs, log_addr_type), 35);
        assert_eq!(offset_of!(CecLogAddrs, all_device_types), 39);
        assert_eq!(offset_of!(CecLogAddrs, features), 43);

        assert_eq!(offset_of!(CecEvent, event), 8);
        assert_eq!(offset_of!(CecEvent, raw), 16);

        assert_eq!(offset_of!(CecEventStateChange, log_addr_mask), 2);
        assert_eq!(offset_of!(CecEventStateChange, have_conn_info), 4);
        assert_eq!(offset_of!(V4l2Control, value), 4);
    }

    /// The values the Go package computes (asm-generic encoding).
    #[test]
    #[cfg(not(any(
        target_arch = "powerpc",
        target_arch = "powerpc64",
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    )))]
    fn ioctl_numbers() {
        assert_eq!(CEC_ADAP_G_PHYS_ADDR, 0x8002_6101);
        assert_eq!(CEC_ADAP_G_LOG_ADDRS, 0x805c_6103);
        assert_eq!(CEC_ADAP_S_LOG_ADDRS, 0xc05c_6104);
        assert_eq!(CEC_TRANSMIT, 0xc038_6105);
        assert_eq!(CEC_RECEIVE, 0xc038_6106);
        assert_eq!(CEC_DQEVENT, 0xc050_6107);
        assert_eq!(CEC_S_MODE, 0x4004_6109);
        assert_eq!(VIDIOC_S_CTRL, 0xc008_561c);
    }

    #[test]
    fn transmit_results_are_recognised() {
        let rx = |tx_status, rx_status| CecMsg {
            tx_status,
            rx_status,
            ..CecMsg::default()
        };
        assert!(rx(CEC_TX_STATUS_OK, 0).is_transmit_result());
        assert!(rx(CEC_TX_STATUS_NACK, 0).is_transmit_result());
        assert!(
            !rx(0, CEC_RX_STATUS_OK).is_transmit_result(),
            "from the bus"
        );
        assert!(
            !rx(CEC_TX_STATUS_OK, CEC_RX_STATUS_OK).is_transmit_result(),
            "reply to a transmit"
        );
    }

    #[test]
    fn event_payloads() {
        let mut ev = CecEvent::default();
        // phys_addr = 0x1000, log_addr_mask = 0x0010, have_conn_info = 1,
        // laid out as in C.
        let mut bytes = [0u8; 8];
        bytes[..2].copy_from_slice(&0x1000u16.to_ne_bytes());
        bytes[2..4].copy_from_slice(&0x0010u16.to_ne_bytes());
        bytes[4..6].copy_from_slice(&1u16.to_ne_bytes());
        ev.raw[0] = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
        ev.raw[1] = u32::from_ne_bytes(bytes[4..].try_into().unwrap());
        assert_eq!(
            ev.state_change(),
            CecEventStateChange {
                phys_addr: 0x1000,
                log_addr_mask: 0x0010,
                have_conn_info: 1,
            }
        );
        ev.raw[0] = 7;
        assert_eq!(ev.lost_msgs(), CecEventLostMsgs { lost_msgs: 7 });
    }
}
