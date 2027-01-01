mod common;

use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use cec_playback::{
    AbortReason, Device, Error, Event, FnSink, Key, LogicalAddr, Message, Opcode, Options,
    PhysAddr, PowerStatus, Received, State, StopToken,
};
use common::{drain, frame, new_test_device, FakeTransport, CONNECTED};

#[test]
fn encode_decode_round_trip() {
    let m = Message::new(
        LogicalAddr::PLAYBACK_1,
        LogicalAddr::BROADCAST,
        Opcode::ActiveSource,
        &[0x10, 0x00],
    );
    let b = m.encode().unwrap();
    assert_eq!(b, [0x4f, 0x82, 0x10, 0x00]);
    assert_eq!(Message::decode(&b).unwrap(), m);
    assert!(matches!(
        Message::decode(&[0; 17]),
        Err(Error::MessageTooLong(17))
    ));
    assert!(matches!(Message::decode(&[]), Err(Error::EmptyMessage)));
    assert_eq!(
        Message::decode(&[0x04]).unwrap().opcode,
        None,
        "single byte frame is a poll"
    );
    assert_eq!(
        Message::poll(LogicalAddr::TV, LogicalAddr::PLAYBACK_1)
            .encode()
            .unwrap(),
        [0x04]
    );
}

#[test]
fn encode_errors() {
    let long = Message::new(
        LogicalAddr::TV,
        LogicalAddr::BROADCAST,
        Opcode::SetOsdName,
        &[b'x'; 15],
    );
    assert!(matches!(long.encode(), Err(Error::MessageTooLong(17))));
    let mut poll = Message::poll(LogicalAddr::TV, LogicalAddr::PLAYBACK_1);
    poll.operands.push(1);
    assert!(matches!(poll.encode(), Err(Error::OperandsWithoutOpcode)));
    assert_eq!(LogicalAddr::new(16), None);
}

#[test]
fn message_display() {
    assert_eq!(
        frame(&[0x4f, 0x82, 0x10, 0x00]).to_string(),
        "4->F op=82 10 00"
    );
    assert_eq!(frame(&[0x04]).to_string(), "0->4 poll");
}

#[test]
fn phys_addr_display() {
    assert_eq!(PhysAddr(0x1200).to_string(), "1.2.0.0");
}

#[test]
fn key_press_release() {
    let (d, _, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x04, 0x44, 0x01])); // Up
    d.handle(&frame(&[0x04, 0x45]));
    assert_eq!(
        drain(&ev),
        [
            Event::Key {
                key: Key::Up,
                pressed: true
            },
            Event::Key {
                key: Key::Up,
                pressed: false
            },
        ]
    );
}

/// A Samsung TV sends Return as `<Vendor Remote Button Down>` 0x91 (seen
/// on a 2020s Samsung 4K set, with the Go library), and sometimes no Up.
#[test]
fn samsung_vendor_remote_buttons() {
    let (d, _, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x04, 0x8a, 0x91]));
    d.handle(&frame(&[0x04, 0x8b]));
    d.handle(&frame(&[0x04, 0x8a, 0x91]));
    d.handle(&frame(&[0x04, 0x44, 0x03])); // Left, no Up before it
    let k = |key, pressed| Event::Key { key, pressed };
    assert_eq!(
        drain(&ev),
        [
            k(Key::Back, true),
            k(Key::Back, false),
            k(Key::Back, true),
            k(Key::Back, false),
            k(Key::Left, true),
        ]
    );
}

#[test]
fn key_change_without_release_releases_previous() {
    let (d, _, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x04, 0x44, 0x03])); // Left
    d.handle(&frame(&[0x04, 0x44, 0x00])); // Select
    assert_eq!(
        drain(&ev),
        [
            Event::Key {
                key: Key::Left,
                pressed: true
            },
            Event::Key {
                key: Key::Left,
                pressed: false
            },
            Event::Key {
                key: Key::Select,
                pressed: true
            },
        ]
    );
}

#[test]
fn release_without_press_is_ignored() {
    let (d, _, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x04, 0x45]));
    assert_eq!(drain(&ev), []);
}

#[test]
fn replies_to_queries() {
    let (d, ft, _ev) = new_test_device(Options::default().with_osd_name("Living room"));
    ft.take();
    d.handle(&frame(&[0x04, 0x46])); // Give OSD Name
    d.handle(&frame(&[0x04, 0x8f])); // Give Device Power Status
    d.handle(&frame(&[0x04, 0x8d, 0x02])); // Menu Request (query)
    let sent = ft.take();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert_eq!(sent[0].opcode, Some(Opcode::SetOsdName));
    assert_eq!(sent[0].operands, b"Living room");
    assert_eq!(sent[0].destination, LogicalAddr::TV);
    assert_eq!(sent[0].initiator, LogicalAddr::PLAYBACK_1);
    assert_eq!(sent[1].opcode, Some(Opcode::ReportPowerStatus));
    assert_eq!(sent[1].operands, [PowerStatus::On as u8]);
    assert_eq!(sent[2].opcode, Some(Opcode::MenuStatus));
    assert_eq!(sent[2].operands, [0x00]);
}

#[test]
fn osd_name_defaults_and_truncation() {
    let (d, ft, _ev) = new_test_device(Options::default().with_osd_name(""));
    ft.take();
    d.handle(&frame(&[0x04, 0x46]));
    assert_eq!(ft.take()[0].operands, b"Linux");

    let (d, ft, _ev) = new_test_device(Options::default().with_osd_name("A very long device name"));
    ft.take();
    d.handle(&frame(&[0x04, 0x46]));
    assert_eq!(ft.take()[0].operands, b"A very long de");
}

#[test]
fn set_stream_path_makes_us_active() {
    let (d, ft, ev) = new_test_device(Options::default());
    drain(&ev);
    ft.take();
    d.handle(&frame(&[0x0f, 0x86, 0x10, 0x00]));
    assert!(d.is_active());
    let sent = ft.take();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].opcode, Some(Opcode::ActiveSource));
    assert!(sent[0].is_broadcast());
    assert_eq!(sent[0].operands, [0x10, 0x00]);

    // Another source takes over.
    d.handle(&frame(&[0x8f, 0x82, 0x20, 0x00]));
    assert!(!d.is_active());
    assert_eq!(drain(&ev), [Event::ActiveSource, Event::InactiveSource]);
}

#[test]
fn request_active_source_answered_only_when_active() {
    let (d, ft, _ev) = new_test_device(Options::default());
    ft.take();
    d.handle(&frame(&[0x0f, 0x85]));
    assert_eq!(ft.take(), []);
    d.one_touch_play();
    ft.take();
    d.handle(&frame(&[0x0f, 0x85]));
    let sent = ft.take();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].opcode, Some(Opcode::ActiveSource));
}

#[test]
fn routing_change_and_information() {
    let (d, _ft, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x0f, 0x80, 0x20, 0x00, 0x10, 0x00])); // to us
    assert!(d.is_active());
    d.handle(&frame(&[0x0f, 0x81, 0x30, 0x00])); // elsewhere
    assert!(!d.is_active());
    assert_eq!(drain(&ev), [Event::ActiveSource, Event::InactiveSource]);
}

#[test]
fn standby_event() {
    let (d, _, ev) = new_test_device(Options::default());
    drain(&ev);
    d.handle(&frame(&[0x0f, 0x36]));
    assert_eq!(drain(&ev), [Event::Standby]);
}

#[test]
fn standby_tv_sends_standby() {
    let (d, ft, _ev) = new_test_device(Options::default());
    ft.take();
    d.standby_tv();
    assert_eq!(
        ft.take(),
        [Message::new(
            LogicalAddr::PLAYBACK_1,
            LogicalAddr::TV,
            Opcode::Standby,
            &[]
        )]
    );
}

#[test]
fn unknown_directed_opcode_is_aborted() {
    let (d, ft, _ev) = new_test_device(Options::default());
    ft.take();
    d.handle(&frame(&[0x04, 0x33])); // Clear Analogue Timer: not supported
    let sent = ft.take();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].opcode, Some(Opcode::FeatureAbort));
    assert_eq!(sent[0].operands, [0x33, AbortReason::Unrecognized as u8]);
    assert_eq!(sent[0].destination, LogicalAddr::TV);

    d.handle(&frame(&[0x0f, 0x33])); // broadcast: never abort
    assert_eq!(ft.take(), [], "aborted a broadcast");
    d.handle(&frame(&[0x05, 0x33])); // addressed to someone else
    assert_eq!(ft.take(), []);
}

#[test]
fn wake_tv_on_connect() {
    let ft = FakeTransport::with_state(State::DISCONNECTED);
    let (tx, ev) = mpsc::sync_channel(8);
    let d = Device::new(ft.clone(), Options::default().with_wake_tv(true), tx);
    d.handle_state(State::DISCONNECTED);
    assert_eq!(ft.take(), [], "sent while disconnected");
    d.handle_state(CONNECTED);
    let sent = ft.take();
    // One Touch Play, then the audio system and TV vendor queries.
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert_eq!(sent[0].opcode, Some(Opcode::ImageViewOn));
    assert_eq!(sent[1].opcode, Some(Opcode::ActiveSource));
    assert_eq!(sent[2].opcode, Some(Opcode::GiveSystemAudioModeStatus));
    assert_eq!(sent[3].opcode, Some(Opcode::GiveDeviceVendorId));
    assert_eq!(drain(&ev), [Event::Connected, Event::ActiveSource]);

    d.handle_state(State::DISCONNECTED);
    assert_eq!(drain(&ev), [Event::Disconnected]);
}

#[test]
fn events_dropped_when_channel_full() {
    let ft = FakeTransport::with_state(CONNECTED);
    let (tx, ev) = mpsc::sync_channel(1);
    let d = Device::new(ft, Options::default(), tx);
    d.handle_state(CONNECTED); // fills the channel
    d.handle(&frame(&[0x0f, 0x36])); // dropped, must not block
    assert_eq!(drain(&ev), [Event::Connected]);
}

#[test]
fn fn_sink() {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let d = Device::new(
        FakeTransport::with_state(CONNECTED),
        Options::default(),
        FnSink(move |e| tx.lock().unwrap().send(e).unwrap()),
    );
    d.handle_state(CONNECTED);
    assert_eq!(rx.try_recv().unwrap(), Event::Connected);
}

#[test]
fn run_processes_transport_until_stopped() {
    let ft = FakeTransport::with_state(State::DISCONNECTED);
    ft.push(Ok(Received::State(CONNECTED)));
    ft.push(Ok(Received::Message(frame(&[0x04, 0x44, 0x2b])))); // Enter
    ft.push(Ok(Received::Message(frame(&[0x04, 0x45]))));
    let (tx, ev) = mpsc::sync_channel(32);
    let d = Arc::new(Device::new(ft.clone(), Options::default(), tx));
    let stop = StopToken::new();
    let runner = {
        let (d, stop) = (d.clone(), stop.clone());
        std::thread::spawn(move || d.run(&stop))
    };
    let mut got = Vec::new();
    while got.len() < 3 {
        got.push(ev.recv_timeout(Duration::from_secs(5)).expect("event"));
    }
    stop.stop();
    runner.join().unwrap().unwrap();
    assert_eq!(
        got,
        [
            Event::Connected,
            Event::Key {
                key: Key::Enter,
                pressed: true
            },
            Event::Key {
                key: Key::Enter,
                pressed: false
            },
        ]
    );
}

#[test]
fn run_returns_transport_error() {
    let ft = FakeTransport::with_state(CONNECTED);
    ft.push(Err(Error::Device));
    let (tx, _ev) = mpsc::sync_channel(32);
    let d = Device::new(ft, Options::default(), tx);
    assert!(matches!(d.run(&StopToken::new()), Err(Error::Device)));
}

#[test]
fn device_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Device<Arc<FakeTransport>>>();
    assert_send_sync::<Device<cec_playback::Adapter>>();
}

#[test]
fn device_state_is_the_transports() {
    let (d, ft, _ev) = new_test_device(Options::default());
    assert_eq!(d.state(), CONNECTED);
    *ft.state.lock().unwrap() = State::DISCONNECTED;
    assert_eq!(d.state(), State::DISCONNECTED);
}
