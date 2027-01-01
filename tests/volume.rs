mod common;

use std::sync::mpsc;

use cec_playback::{
    AbortReason, Device, Key, LogicalAddr, Message, Opcode, Options, PhysAddr, State, VolumeTarget,
};
use common::{frame, new_test_device, FakeTransport, CONNECTED};

const ME: LogicalAddr = LogicalAddr::PLAYBACK_1;
const TV: LogicalAddr = LogicalAddr::TV;
const AUDIO: LogicalAddr = LogicalAddr::AUDIO_SYSTEM;

/// The pressed/released pair a volume method should send.
fn key_frames(to: LogicalAddr, key: Key) -> [Message; 2] {
    [
        Message::new(ME, to, Opcode::UserControlPressed, &[key.code()]),
        Message::new(ME, to, Opcode::UserControlReleased, &[]),
    ]
}

fn with_target(target: VolumeTarget) -> Options {
    Options::default().with_volume_target(target)
}

#[test]
fn exact_frames_for_each_method() {
    let (d, ft, _ev) = new_test_device(Options::default());
    ft.take();
    d.volume_up();
    assert_eq!(ft.take(), key_frames(TV, Key::VolumeUp));
    d.volume_down();
    assert_eq!(ft.take(), key_frames(TV, Key::VolumeDown));
    d.mute();
    assert_eq!(ft.take(), key_frames(TV, Key::Mute));

    // On the wire: 0x40 0x44 0x41, then 0x40 0x45.
    let [pressed, released] = key_frames(TV, Key::VolumeUp);
    assert_eq!(pressed.encode().unwrap(), [0x40, 0x44, 0x41]);
    assert_eq!(released.encode().unwrap(), [0x40, 0x45]);
    assert_eq!(
        key_frames(TV, Key::VolumeDown)[0].encode().unwrap(),
        [0x40, 0x44, 0x42]
    );
    assert_eq!(
        key_frames(AUDIO, Key::Mute)[0].encode().unwrap(),
        [0x45, 0x44, 0x43]
    );
}

#[test]
fn auto_target_is_tv_without_audio_system() {
    let (d, ft, _ev) = new_test_device(Options::default());
    assert!(!d.audio_system_present());
    ft.take();
    d.volume_up();
    assert_eq!(ft.take(), key_frames(TV, Key::VolumeUp));
}

#[test]
fn auto_target_is_audio_system_after_message_from_5() {
    for msg in [
        &[0x54, 0x7e, 0x01][..],         // <System Audio Mode Status> on, to us
        &[0x5f, 0x84, 0x20, 0x00, 0x05], // <Report Physical Address>
        &[0x5f, 0x72, 0x01],             // <Set System Audio Mode> on
        &[0x5f, 0x82, 0x20, 0x00],       // <Active Source>
    ] {
        let (d, ft, _ev) = new_test_device(Options::default());
        ft.take();
        d.handle(&frame(msg));
        assert!(d.audio_system_present(), "{msg:02x?}");
        assert_eq!(ft.take(), [], "replied to {msg:02x?}");
        d.mute();
        assert_eq!(ft.take(), key_frames(AUDIO, Key::Mute), "{msg:02x?}");
    }
}

#[test]
fn messages_from_others_dont_mark_audio_system() {
    let (d, _ft, _ev) = new_test_device(Options::default());
    d.handle(&frame(&[0x0f, 0x72, 0x01])); // <Set System Audio Mode> from the TV
    d.handle(&frame(&[0x05, 0x7d])); // to address 5, not from it
    assert!(!d.audio_system_present());
}

#[test]
fn asks_audio_system_on_connect() {
    let ft = FakeTransport::with_state(State::DISCONNECTED);
    let (tx, _ev) = mpsc::sync_channel(8);
    let d = Device::new(ft.clone(), Options::default(), tx);
    d.handle_state(State::DISCONNECTED);
    assert_eq!(ft.take(), [], "sent while disconnected");
    d.handle_state(CONNECTED);
    // The TV vendor query follows (see tests/vendor.rs).
    assert_eq!(
        ft.take(),
        [
            Message::new(ME, AUDIO, Opcode::GiveSystemAudioModeStatus, &[]),
            Message::new(ME, TV, Opcode::GiveDeviceVendorId, &[]),
        ]
    );
    // Not again while still connected.
    d.handle_state(CONNECTED);
    assert_eq!(ft.take(), []);
    // Again after reconnecting.
    d.handle_state(State::DISCONNECTED);
    d.handle_state(CONNECTED);
    // The TV vendor query follows (see tests/vendor.rs).
    assert_eq!(
        ft.take(),
        [
            Message::new(ME, AUDIO, Opcode::GiveSystemAudioModeStatus, &[]),
            Message::new(ME, TV, Opcode::GiveDeviceVendorId, &[]),
        ]
    );
}

#[test]
fn disconnect_clears_audio_system() {
    let (d, ft, _ev) = new_test_device(Options::default());
    d.handle(&frame(&[0x54, 0x7e, 0x01]));
    assert!(d.audio_system_present());
    // Losing only the logical address keeps it: the link is still there.
    d.handle_state(State {
        phys: CONNECTED.phys,
        logical: LogicalAddr::UNREGISTERED,
    });
    assert!(d.audio_system_present());
    d.handle_state(State {
        phys: PhysAddr::INVALID,
        logical: LogicalAddr::UNREGISTERED,
    });
    assert!(!d.audio_system_present());
    d.handle_state(CONNECTED);
    ft.take();
    d.volume_down();
    assert_eq!(ft.take(), key_frames(TV, Key::VolumeDown));
}

#[test]
fn override_tv() {
    let (d, ft, _ev) = new_test_device(with_target(VolumeTarget::Tv));
    d.handle(&frame(&[0x54, 0x7e, 0x01]));
    assert!(d.audio_system_present());
    ft.take();
    d.volume_up();
    assert_eq!(ft.take(), key_frames(TV, Key::VolumeUp));
}

#[test]
fn override_audio_system() {
    let (d, ft, _ev) = new_test_device(with_target(VolumeTarget::AudioSystem));
    assert!(!d.audio_system_present());
    ft.take();
    d.volume_up();
    d.mute();
    let mut want = key_frames(AUDIO, Key::VolumeUp).to_vec();
    want.extend(key_frames(AUDIO, Key::Mute));
    assert_eq!(ft.take(), want);
}

#[test]
fn default_target_is_auto() {
    assert_eq!(Options::default().volume_target, VolumeTarget::Auto);
}

#[test]
fn not_connected_sends_from_unregistered() {
    // Like standby_tv: the frames go out from the current (unclaimed)
    // address, and the adapter rejects them.
    let ft = FakeTransport::with_state(State::DISCONNECTED);
    let (tx, _ev) = mpsc::sync_channel(8);
    let d = Device::new(ft.clone(), Options::default(), tx);
    d.handle_state(State::DISCONNECTED);
    d.standby_tv();
    d.volume_up();
    let sent = ft.take();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent
        .iter()
        .all(|m| m.initiator == LogicalAddr::UNREGISTERED));
    assert_eq!(sent[1].opcode, Some(Opcode::UserControlPressed));
    assert_eq!(sent[1].destination, TV);
}

#[test]
fn directed_audio_opcodes_still_aborted() {
    let (d, ft, _ev) = new_test_device(Options::default());
    ft.take();
    d.handle(&frame(&[0x04, 0x7d])); // <Give System Audio Mode Status> to us
    d.handle(&frame(&[0x04, 0x72, 0x01])); // <Set System Audio Mode> to us
    let sent = ft.take();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(
        sent[0].operands,
        [0x7d, AbortReason::Unrecognized as u8],
        "{sent:?}"
    );
    assert_eq!(sent[1].operands, [0x72, AbortReason::Unrecognized as u8]);
}

#[test]
fn volume_keys_received_still_arrive_as_keys() {
    let (d, _ft, ev) = new_test_device(Options::default());
    common::drain(&ev);
    d.handle(&frame(&[0x04, 0x44, 0x41]));
    d.handle(&frame(&[0x04, 0x45]));
    assert_eq!(
        common::drain(&ev),
        [
            cec_playback::Event::Key {
                key: Key::VolumeUp,
                pressed: true
            },
            cec_playback::Event::Key {
                key: Key::VolumeUp,
                pressed: false
            },
        ]
    );
}
