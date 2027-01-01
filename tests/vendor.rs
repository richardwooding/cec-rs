//! TV brands: the vendor quirks, ported from the Go library's
//! vendor_test.go.

mod common;

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cec_playback::{
    Device, Error, Event, Key, LogicalAddr, Message, Opcode, Options, PhysAddr, PowerStatus,
    Received, State, Transport, VENDOR_LG, VENDOR_PANASONIC, VENDOR_PHILIPS, VENDOR_SAMSUNG,
    VENDOR_TOSHIBA,
};
use common::{drain, frame, new_test_device, FakeTransport, CONNECTED};

const ME: LogicalAddr = LogicalAddr::PLAYBACK_1;
const TV: LogicalAddr = LogicalAddr::TV;
const BC: LogicalAddr = LogicalAddr::BROADCAST;
const US: [u8; 2] = [0x10, 0x00];
const CAPS: [u8; 12] = [
    0x10, 0x02, 0xff, 0xff, 0x00, 0x05, 0x05, 0x45, 0x55, 0x5c, 0x58, 0x32,
];
const VC: u8 = 0x89; // <Vendor Command>
const VCID: u8 = 0xa0; // <Vendor Command With ID>

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct CaptureLogger;

impl log::Log for CaptureLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            WARNINGS.with(|w| w.borrow_mut().push(r.args().to_string()));
        }
    }
    fn flush(&self) {}
}

static LOGGER: CaptureLogger = CaptureLogger;

fn take_warnings() -> Vec<String> {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}

/// A `FakeTransport` with `set_vendor_id`.
struct VendorTransport {
    inner: Arc<FakeTransport>,
    calls: Mutex<Vec<u32>>,
    fail: Mutex<bool>,
}

impl VendorTransport {
    fn calls(&self) -> Vec<u32> {
        self.calls.lock().unwrap().clone()
    }
    fn set_fail(&self, fail: bool) {
        *self.fail.lock().unwrap() = fail;
    }
}

impl Transport for VendorTransport {
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error> {
        self.inner.receive(timeout)
    }
    fn transmit(&self, msg: &Message) -> Result<(), Error> {
        self.inner.transmit(msg)
    }
    fn state(&self) -> State {
        self.inner.state()
    }
    fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        self.calls.lock().unwrap().push(vendor_id);
        if *self.fail.lock().unwrap() {
            Err(Error::Device)
        } else {
            Ok(())
        }
    }
}

/// The TV's `<Device Vendor ID>` broadcast for `v`.
fn vendor_frame(v: u32) -> Message {
    frame(&[0x0f, 0x87, (v >> 16) as u8, (v >> 8) as u8, v as u8])
}

type TestDevice = (
    Device<Arc<FakeTransport>>,
    Arc<FakeTransport>,
    Receiver<Event>,
);

/// A connected device whose TV has reported vendor `v` (none if 0), with
/// the connect traffic and events drained.
fn new_vendor_device(v: u32, opts: Options) -> TestDevice {
    let (d, ft, ev) = new_test_device(opts);
    if v != 0 {
        d.handle(&vendor_frame(v));
    }
    ft.take();
    drain(&ev);
    (d, ft, ev)
}

fn new_match_device(
    opts: Options,
) -> (
    Device<Arc<VendorTransport>>,
    Arc<VendorTransport>,
    Receiver<Event>,
) {
    let vt = Arc::new(VendorTransport {
        inner: FakeTransport::with_state(CONNECTED),
        calls: Mutex::default(),
        fail: Mutex::default(),
    });
    let (tx, ev) = mpsc::sync_channel(32);
    let d = Device::new(vt.clone(), opts, tx);
    d.handle_state(CONNECTED);
    vt.inner.take();
    drain(&ev);
    (d, vt, ev)
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, pressed }
}

fn handle_all(d: &Device<Arc<FakeTransport>>, frames: &[&[u8]]) {
    for f in frames {
        d.handle(&frame(f));
    }
}

#[test]
fn vendor_query_on_connect() {
    let ft = FakeTransport::with_state(State::DISCONNECTED);
    let (tx, _ev) = mpsc::sync_channel(8);
    let d = Device::new(ft.clone(), Options::default(), tx);
    d.handle_state(State::DISCONNECTED);
    d.handle_state(CONNECTED);
    assert_eq!(
        ft.take(),
        [
            Message::new(
                ME,
                LogicalAddr::AUDIO_SYSTEM,
                Opcode::GiveSystemAudioModeStatus,
                &[]
            ),
            Message::new(ME, TV, Opcode::GiveDeviceVendorId, &[]),
        ]
    );
}

#[test]
fn tv_vendor_id() {
    let (d, ft, _ev) = new_test_device(Options::default());
    assert_eq!(d.tv_vendor_id(), None, "known before the TV reported it");
    // From another device: not the TV's.
    d.handle(&frame(&[0x5f, 0x87, 0x00, 0xe0, 0x91]));
    assert_eq!(d.tv_vendor_id(), None, "taken from logical address 5");
    // Too short.
    d.handle(&frame(&[0x0f, 0x87, 0x00, 0xe0]));
    assert_eq!(d.tv_vendor_id(), None, "taken from a short message");
    d.handle(&frame(&[0x04, 0x87, 0x00, 0xe0, 0x91])); // the reply to our query
    assert_eq!(d.tv_vendor_id(), Some(VENDOR_LG));
    let sent = ft.take();
    assert_eq!(sent.len(), 2, "only the connect queries: {sent:?}");
    // Forgotten on disconnect.
    d.handle_state(State::DISCONNECTED);
    assert_eq!(d.tv_vendor_id(), None, "still known after disconnect");
}

#[test]
fn vendor_constants() {
    assert_eq!(VENDOR_SAMSUNG, 0x0000f0);
    assert_eq!(VENDOR_TOSHIBA, 0x000039);
    assert_eq!(VENDOR_PHILIPS, 0x00903e);
    assert_eq!(VENDOR_LG, 0x00e091);
    assert_eq!(VENDOR_PANASONIC, 0x008045);
}

#[test]
fn toshiba_vendor_keys() {
    // No TV-vendor check: the message names its vendor.
    let (d, ft, ev) = new_vendor_device(0, Options::default());
    handle_all(
        &d,
        &[
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x44, 0x10],
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x45],
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x44, 0x11],
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x45],
        ],
    );
    assert_eq!(
        drain(&ev),
        [
            key(Key::TOP_MENU, true),
            key(Key::TOP_MENU, false),
            key(Key::DVD_MENU, true),
            key(Key::DVD_MENU, false),
        ]
    );
    // Other keys, wrong lengths and other vendors' IDs are ignored, and
    // vendor commands are never feature-aborted.
    handle_all(
        &d,
        &[
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x44, 0x01],
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x44, 0x10, 0x00],
            &[0x04, VCID, 0x00, 0x00, 0x39, 0x44],
            &[0x04, VCID, 0x00, 0x00, 0x39],
            &[0x04, VCID, 0x00, 0x00, 0xf0, 0x44, 0x10],
            &[0x04, VCID, 0x00, 0x80, 0x45, 0x44, 0x10],
        ],
    );
    assert_eq!(drain(&ev), []);
    assert_eq!(ft.take(), []);
    assert_eq!(Key::TOP_MENU.to_string(), "MediaTopMenu");
    assert_eq!(Key::DVD_MENU.to_string(), "MediaContextMenu");
    assert_eq!(Key::TOP_MENU, Key::MediaTopMenu);
    assert_eq!(Key::DVD_MENU.code(), 0x11);
}

#[test]
fn philips_repeats() {
    let (d, _, ev) = new_vendor_device(VENDOR_PHILIPS, Options::default());
    let press = |k: Key| d.handle(&frame(&[0x04, 0x44, k.code()]));
    let release = || d.handle(&frame(&[0x04, 0x45]));

    // Held navigation, digit, colour and Exit keys: a release before each repeat.
    for k in [
        Key::Up,
        Key::LeftDown,
        Key::Digit5,
        Key::Blue,
        Key::F5,
        Key::Exit,
    ] {
        press(k);
        press(k);
        release();
        assert_eq!(
            drain(&ev),
            [key(k, true), key(k, false), key(k, true), key(k, false)],
            "{k}"
        );
    }
    // Any other key: repeats are dropped (Info "sticks" on a Philips).
    for k in [Key::DisplayInfo, Key::Play, Key::RootMenu, Key::Back] {
        press(k);
        press(k);
        press(k);
        release();
        assert_eq!(drain(&ev), [key(k, true), key(k, false)], "{k}");
    }
    // After a release the same key is a new press.
    press(Key::Play);
    release();
    press(Key::Play);
    release();
    assert_eq!(drain(&ev).len(), 4);
}

/// Other TVs keep the plain behaviour: a repeated press is another press.
#[test]
fn repeats_unchanged_for_other_tvs() {
    for v in [0, VENDOR_SAMSUNG, VENDOR_LG] {
        let (d, _, ev) = new_vendor_device(v, Options::default());
        handle_all(
            &d,
            &[
                &[0x04, 0x44, Key::DisplayInfo.code()],
                &[0x04, 0x44, Key::DisplayInfo.code()],
                &[0x04, 0x44, Key::Up.code()],
                &[0x04, 0x44, Key::Up.code()],
            ],
        );
        assert_eq!(
            drain(&ev),
            [
                key(Key::DisplayInfo, true),
                key(Key::DisplayInfo, true),
                key(Key::DisplayInfo, false),
                key(Key::Up, true),
                key(Key::Up, true),
            ],
            "vendor {v:#x}"
        );
    }
}

#[test]
fn lg_simplink() {
    let (d, ft, ev) = new_vendor_device(VENDOR_LG, Options::default());

    d.handle(&frame(&[0x04, VC, 0x01]));
    assert_eq!(
        ft.take(),
        [Message::new(ME, TV, Opcode::VendorCommand, &[0x02, 0x05])]
    );

    d.handle(&frame(&[0x04, VC, 0x04, 0x01]));
    assert_eq!(
        ft.take(),
        [Message::new(ME, TV, Opcode::VendorCommand, &[0x05, 0x01])]
    );

    d.handle(&frame(&[0x04, VC, 0x0b]));
    d.handle(&frame(&[0x04, VC, 0xa0]));
    let on = Message::new(ME, TV, Opcode::ReportPowerStatus, &[PowerStatus::On as u8]);
    assert_eq!(ft.take(), [on.clone(), on]);

    assert!(!d.is_active(), "active before power on");
    d.handle(&frame(&[0x04, VC, 0x03, 0x00]));
    assert_eq!(ft.take(), [Message::new(ME, BC, Opcode::ActiveSource, &US)]);
    assert!(d.is_active(), "not active after the TV's power on");
    assert_eq!(drain(&ev), [Event::ActiveSource]);

    // Broadcast init, connect and power-status requests have no one to
    // answer for; unknown commands, wrong lengths and other initiators are
    // ignored.
    handle_all(
        &d,
        &[
            &[0x0f, VC, 0x01],
            &[0x0f, VC, 0x04, 0x01],
            &[0x0f, VC, 0xa0],
            &[0x04, VC, 0x01, 0x00],
            &[0x04, VC, 0x04],
            &[0x04, VC, 0x42],
            &[0x54, VC, 0x01],
        ],
    );
    assert_eq!(ft.take(), []);
}

#[test]
fn panasonic_capabilities() {
    let caps = Message::new(ME, TV, Opcode::VendorCommand, &CAPS);
    let active = Message::new(ME, BC, Opcode::ActiveSource, &US);
    let (d, ft, _ev) = new_vendor_device(VENDOR_PANASONIC, Options::default());

    d.handle(&frame(&[0x04, VC, 0x10, 0x01, 0x05]));
    assert_eq!(ft.take(), std::slice::from_ref(&caps));

    // Power-up broadcast: capabilities, and Active Source only while active.
    d.handle(&frame(&[0x0f, VCID, 0x00, 0x80, 0x45, 0x20, 0x00]));
    assert_eq!(ft.take(), std::slice::from_ref(&caps));

    d.one_touch_play();
    ft.take();
    d.handle(&frame(&[0x0f, VCID, 0x00, 0x80, 0x45, 0x20, 0x00]));
    assert_eq!(ft.take(), [caps.clone(), active.clone()]);
    d.handle(&frame(&[0x04, VC, 0x10, 0x01, 0x03]));
    assert_eq!(ft.take(), [caps.clone(), active.clone()]);

    handle_all(
        &d,
        &[
            &[0x0f, VC, 0x10, 0x01, 0x05],                     // broadcast
            &[0x04, VC, 0x10, 0x01],                           // short
            &[0x04, VC, 0x10, 0x02, 0x05],                     // not a request
            &[0x0f, VCID, 0x00, 0x80, 0x45, 0x20, 0x01],       // powered down
            &[0x04, VCID, 0x00, 0x80, 0x45, 0x20, 0x00],       // not broadcast
            &[0x5f, VCID, 0x00, 0x80, 0x45, 0x20, 0x00],       // not the TV
            &[0x0f, VCID, 0x00, 0xe0, 0x91, 0x20, 0x00],       // LG's ID
            &[0x54, VC, 0x10, 0x01, 0x05],                     // not the TV
            &[0x04, VCID, 0x00, 0x80, 0x45],                   // nothing after the ID
            &[0x04, VCID, 0x00, 0x80],                         // short ID
            &[0x0f, VCID, 0x00, 0x80, 0x45, 0x06, 0x05],       // VL_UNKNOWN1: ignored
            &[0x04, VC, 0x10, 0x01, 0x05, 0x00],               // long
            &[0x04, VC, 0x01],                                 // LG init
            &[0x04, VC, 0x03, 0x00],                           // LG power on
            &[0x04, VCID, 0x00, 0x80, 0x45, 0x44, 0x10],       // Toshiba keys, Panasonic ID
            &[0x0f, VCID, 0x00, 0x80, 0x45, 0x20],             // short power change
            &[0x04, VCID, 0x00, 0x80, 0x45, 0x20, 0x00, 0x00], // directed
            &[0x0f, VCID, 0x00, 0x80, 0x44, 0x20, 0x00],       // wrong ID
            &[0x0f, VCID, 0x00, 0x80, 0x45, 0x21, 0x00],       // not a power change
            &[0x04, VC, 0x11, 0x01, 0x05],                     // not a request
            &[0x04, VCID],                                     // empty
            &[0x0f, VCID, 0x00, 0x80, 0x45, 0x20, 0x00, 0x00], // long power change: answered
        ],
    );
    // Only the last one (a power-up with a trailing byte) is answered.
    assert_eq!(ft.take(), [caps, active]);
}

/// The LG and Panasonic replies need the TV to have reported that vendor.
#[test]
fn vendor_replies_only_for_that_tv() {
    let lg: &[&[u8]] = &[
        &[0x04, VC, 0x01],
        &[0x04, VC, 0x04, 0x01],
        &[0x04, VC, 0x03, 0x00],
        &[0x04, VC, 0x0b],
        &[0x04, VC, 0xa0],
    ];
    let panasonic: &[&[u8]] = &[
        &[0x04, VC, 0x10, 0x01, 0x05],
        &[0x0f, VCID, 0x00, 0x80, 0x45, 0x20, 0x00],
    ];
    for (tv, frames) in [
        (0, lg),
        (VENDOR_SAMSUNG, lg),
        (VENDOR_PANASONIC, lg),
        (VENDOR_PHILIPS, lg),
        (0, panasonic),
        (VENDOR_SAMSUNG, panasonic),
        (VENDOR_LG, panasonic),
        (VENDOR_TOSHIBA, panasonic),
    ] {
        let (d, ft, ev) = new_vendor_device(tv, Options::default());
        handle_all(&d, frames);
        assert_eq!(ft.take(), [], "TV vendor {tv:#x}");
        assert_eq!(drain(&ev), [], "TV vendor {tv:#x}");
        assert!(!d.is_active(), "TV vendor {tv:#x}: became active");
    }
}

#[test]
fn match_tv_vendor() {
    let (d, vt, ev) = new_match_device(
        Options::default()
            .with_match_tv_vendor(true)
            .with_wake_tv(true),
    );
    d.handle(&vendor_frame(VENDOR_LG));
    assert_eq!(vt.calls(), [VENDOR_LG]);
    // The re-claim drops the address and claims it again: no disconnect,
    // no connect, no second One Touch Play, and the vendor is kept.
    d.handle_state(State {
        phys: PhysAddr(0x1000),
        logical: LogicalAddr::UNREGISTERED,
    });
    d.handle_state(CONNECTED);
    assert_eq!(drain(&ev), [], "events during the re-claim");
    assert_eq!(vt.inner.take(), [], "sent during the re-claim");
    assert_eq!(d.tv_vendor_id(), Some(VENDOR_LG));
    // The kernel answers the same vendor again: no second re-claim.
    d.handle(&vendor_frame(VENDOR_LG));
    assert_eq!(vt.calls().len(), 1);
    // A real unplug during a later re-claim is still reported.
    d.handle(&vendor_frame(VENDOR_PANASONIC));
    d.handle_state(State::DISCONNECTED);
    assert_eq!(drain(&ev), [Event::Disconnected]);
    // After reconnecting to the LG TV again, it is claimed again.
    d.handle_state(CONNECTED);
    d.handle(&vendor_frame(VENDOR_LG));
    assert_eq!(vt.calls(), [VENDOR_LG, VENDOR_PANASONIC, VENDOR_LG]);
}

#[test]
fn match_tv_vendor_only_imitated_brands() {
    for v in [VENDOR_LG, VENDOR_PANASONIC, VENDOR_TOSHIBA, VENDOR_PHILIPS] {
        let (d, vt, _) = new_match_device(Options::default().with_match_tv_vendor(true));
        d.handle(&vendor_frame(v));
        assert_eq!(vt.calls(), [v], "vendor {v:#x}");
    }
    for v in [VENDOR_SAMSUNG, 0x080046 /* Sony */, 0x123456] {
        let (d, vt, _) = new_match_device(Options::default().with_match_tv_vendor(true));
        d.handle(&vendor_frame(v));
        assert_eq!(vt.calls(), [], "vendor {v:#x}");
    }
}

#[test]
fn match_tv_vendor_off_by_default() {
    assert!(!Options::default().match_tv_vendor);
    let (d, vt, _) = new_match_device(Options::default());
    d.handle(&vendor_frame(VENDOR_LG));
    assert_eq!(vt.calls(), [], "set_vendor_id without match_tv_vendor");
    assert_eq!(vt.inner.take(), []);
}

#[test]
fn match_tv_vendor_error() {
    take_warnings();
    let (d, vt, ev) = new_match_device(Options::default().with_match_tv_vendor(true));
    vt.set_fail(true);
    d.handle(&vendor_frame(VENDOR_LG));
    let w = take_warnings();
    assert!(
        w.iter()
            .any(|w| w.contains("could not claim the TV's vendor ID")),
        "{w:?}"
    );
    // Not re-claiming: a lost address is a disconnect as usual.
    d.handle_state(State {
        phys: PhysAddr(0x1000),
        logical: LogicalAddr::UNREGISTERED,
    });
    assert_eq!(drain(&ev), [Event::Disconnected]);
    // And it tries again next time.
    vt.set_fail(false);
    d.handle_state(CONNECTED);
    d.handle(&vendor_frame(VENDOR_LG));
    assert_eq!(vt.calls().len(), 2);
}

/// A transport without `set_vendor_id`: the option does nothing (and logs).
#[test]
fn match_tv_vendor_without_setter() {
    take_warnings();
    let (d, ft, ev) = new_vendor_device(0, Options::default().with_match_tv_vendor(true));
    d.handle(&vendor_frame(VENDOR_LG));
    let w = take_warnings();
    assert!(
        w.iter().any(|w| w.contains("Transport::set_vendor_id")),
        "{w:?}"
    );
    d.handle_state(State {
        phys: PhysAddr(0x1000),
        logical: LogicalAddr::UNREGISTERED,
    });
    assert_eq!(drain(&ev), [Event::Disconnected]);
    assert_eq!(ft.take(), []);
}

#[test]
fn options_builders() {
    let o = Options::default()
        .with_osd_name("Kitchen")
        .with_wake_tv(true)
        .with_volume_target(cec_playback::VolumeTarget::AudioSystem)
        .with_match_tv_vendor(true);
    assert_eq!(o.osd_name, "Kitchen");
    assert!(o.wake_tv);
    assert_eq!(o.volume_target, cec_playback::VolumeTarget::AudioSystem);
    assert!(o.match_tv_vendor);
}

#[test]
fn arc_forwards_set_vendor_id() {
    let ft = FakeTransport::with_state(CONNECTED);
    // FakeTransport has no set_vendor_id: the default, through Arc.
    assert!(matches!(
        ft.set_vendor_id(VENDOR_LG),
        Err(Error::Unsupported)
    ));
    let vt = Arc::new(VendorTransport {
        inner: ft,
        calls: Mutex::default(),
        fail: Mutex::default(),
    });
    vt.set_vendor_id(VENDOR_LG).unwrap();
    assert_eq!(vt.calls(), [VENDOR_LG]);
}
