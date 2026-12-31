//! The public kernel ABI module (feature `abi`).
#![cfg(feature = "abi")]

use std::mem::size_of;

use cec_playback::abi::*;
use cec_playback::{Key, Opcode, PhysAddr};

#[test]
fn struct_sizes_match_the_kernel() {
    assert_eq!(size_of::<CecMsg>(), 56);
    assert_eq!(size_of::<CecLogAddrs>(), 92);
    assert_eq!(size_of::<CecEvent>(), 80);
    assert_eq!(size_of::<V4l2Control>(), 8);
}

/// The asm-generic encoding, as on x86, arm and arm64.
#[test]
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm"))]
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
fn constants_agree_with_the_typed_api() {
    assert_eq!(CEC_PHYS_ADDR_INVALID, PhysAddr::INVALID.0);
    assert_eq!(CEC_MAX_MSG_SIZE, cec_playback::MAX_MESSAGE_LEN);
}

/// A TV emulator builds its messages from these.
#[test]
fn build_a_message() {
    let mut cm = CecMsg {
        len: 3,
        ..CecMsg::default()
    };
    cm.msg[..3].copy_from_slice(&[0x04, Opcode::UserControlPressed.code(), Key::Play.code()]);
    assert!(!cm.is_transmit_result());
    cm.tx_status = CEC_TX_STATUS_OK;
    assert!(cm.is_transmit_result());
    cm.rx_status = CEC_RX_STATUS_OK;
    assert!(!cm.is_transmit_result());
}

#[test]
fn event_payloads() {
    let ev = CecEvent {
        event: CEC_EVENT_LOST_MSGS,
        raw: [3; 16],
        ..CecEvent::default()
    };
    assert_eq!(ev.lost_msgs().lost_msgs, 3);
    let ev = CecEvent::default();
    assert_eq!(ev.state_change(), CecEventStateChange::default());
}
