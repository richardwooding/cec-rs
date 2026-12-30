//! Kernel ABI from `include/uapi/linux/cec.h`.
//!
//! Plain data, compiled on every platform so the layout tests run anywhere;
//! only the Linux adapter uses it.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::mem::size_of;

/// `struct cec_msg`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CecMsg {
    pub tx_ts: u64,
    pub rx_ts: u64,
    pub len: u32,
    pub timeout: u32,
    pub sequence: u32,
    pub flags: u32,
    pub msg: [u8; 16],
    pub reply: u8,
    pub rx_status: u8,
    pub tx_status: u8,
    pub tx_arb_lost_cnt: u8,
    pub tx_nack_cnt: u8,
    pub tx_low_drive_cnt: u8,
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

/// `struct cec_log_addrs`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CecLogAddrs {
    pub log_addr: [u8; 4],
    pub log_addr_mask: u16,
    pub cec_version: u8,
    pub num_log_addrs: u8,
    pub vendor_id: u32,
    pub flags: u32,
    pub osd_name: [u8; 15],
    pub primary_device_type: [u8; 4],
    pub log_addr_type: [u8; 4],
    pub all_device_types: [u8; 4],
    pub features: [[u8; 12]; 4],
    // One byte of tail padding follows (4-byte alignment), added by repr(C).
}

/// `struct cec_event`, with the payload union as its `raw` member.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CecEvent {
    pub ts: u64,
    pub event: u32,
    pub flags: u32,
    pub raw: [u32; 16],
}

impl CecEvent {
    /// `state_change.phys_addr`: the first `__u16` of the union.
    pub fn state_change_phys_addr(&self) -> u16 {
        let b = self.raw[0].to_ne_bytes();
        u16::from_ne_bytes([b[0], b[1]])
    }
}

const _: () = assert!(size_of::<CecMsg>() == 56);
const _: () = assert!(size_of::<CecLogAddrs>() == 92);
const _: () = assert!(size_of::<CecEvent>() == 80);

pub(crate) const CEC_MODE_INITIATOR: u32 = 0x1;
pub(crate) const CEC_MODE_FOLLOWER: u32 = 0x1 << 4;

pub(crate) const CEC_LOG_ADDR_TYPE_PLAYBACK: u8 = 3;
pub(crate) const CEC_OP_PRIM_DEVTYPE_PLAYBACK: u8 = 4;
pub(crate) const CEC_OP_ALL_DEVTYPE_PLAYBACK: u8 = 0x10;
pub(crate) const CEC_OP_CEC_VERSION_1_4: u8 = 5;
pub(crate) const CEC_VENDOR_ID_NONE: u32 = 0xffff_ffff;
pub(crate) const CEC_LOG_ADDRS_FL_ALLOW_UNREG_FALLBACK: u32 = 1 << 0;
pub(crate) const CEC_LOG_ADDR_INVALID: u8 = 0xff;

pub(crate) const CEC_TX_STATUS_OK: u8 = 1 << 0;

pub(crate) const CEC_EVENT_STATE_CHANGE: u32 = 1;
pub(crate) const CEC_EVENT_LOST_MSGS: u32 = 2;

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
pub(crate) const fn ioc_typed(dir: u32, ty: u8, nr: u32, size: usize) -> u32 {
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

pub(crate) const R: u32 = dir::READ;
pub(crate) const W: u32 = dir::WRITE;

pub(crate) const CEC_ADAP_G_PHYS_ADDR: u32 = ioc(R, 1, size_of::<u16>());
pub(crate) const CEC_ADAP_G_LOG_ADDRS: u32 = ioc(R, 3, size_of::<CecLogAddrs>());
pub(crate) const CEC_ADAP_S_LOG_ADDRS: u32 = ioc(R | W, 4, size_of::<CecLogAddrs>());
pub(crate) const CEC_TRANSMIT: u32 = ioc(R | W, 5, size_of::<CecMsg>());
pub(crate) const CEC_RECEIVE: u32 = ioc(R | W, 6, size_of::<CecMsg>());
pub(crate) const CEC_DQEVENT: u32 = ioc(R | W, 7, size_of::<CecEvent>());
pub(crate) const CEC_S_MODE: u32 = ioc(W, 9, size_of::<u32>());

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
    }

    #[test]
    fn transmit_results_are_recognised() {
        const CEC_TX_STATUS_NACK: u8 = 1 << 3;
        const CEC_RX_STATUS_OK: u8 = 1 << 0;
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
    fn state_change_phys_addr() {
        let mut ev = CecEvent::default();
        // phys_addr = 0x1000, log_addr_mask = 0x0010, laid out as in C.
        let mut bytes = [0u8; 4];
        bytes[..2].copy_from_slice(&0x1000u16.to_ne_bytes());
        bytes[2..].copy_from_slice(&0x0010u16.to_ne_bytes());
        ev.raw[0] = u32::from_ne_bytes(bytes);
        assert_eq!(ev.state_change_phys_addr(), 0x1000);
    }
}
