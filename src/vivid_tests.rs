//! Integration tests against real kernel CEC adapters, normally the `vivid`
//! test driver's virtual HDMI input (the TV) and output (us). See "Testing
//! against vivid" in the README.
//!
//! They run only when `CEC_TEST_TV` and `CEC_TEST_PLAYBACK` name the two
//! device nodes, and skip otherwise. The hotplug tests also need
//! `CEC_TEST_VIDEO` (the capture node of the TV's HDMI input) and
//! `CEC_TEST_CONNECT` (the value of its `..._is_connected_to` menu control
//! that connects the output); `CEC_TEST_CTRL` overrides that control's id.
//! With `CEC_TEST_REQUIRE` set, a missing `CEC_TEST_TV`/`CEC_TEST_PLAYBACK`
//! fails the tests instead of skipping them (for CI).
//!
//! This is an in-crate `#[cfg(test)]` module rather than a file under
//! `tests/` so that the TV emulator can use the kernel ABI in
//! [`crate::sys`] (public as `cec_playback::abi` with the `abi` feature)
//! whether or not that feature is enabled.
//!
//! The tests share one physical bus, so each holds [`BUS`] for its whole
//! run; they can run alongside the other unit tests.

use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::sys::*;
use crate::{
    Adapter, Device, Error, Event, Key, LogicalAddr, Message, Opcode, Options, PhysAddr, State,
    StopToken, POLL_INTERVAL, VENDOR_LG, VENDOR_PANASONIC, VENDOR_SAMSUNG, VENDOR_TOSHIBA,
};

/// Serialises the tests: they all use the same two adapters.
static BUS: Mutex<()> = Mutex::new(());

const PLAYBACK: LogicalAddr = LogicalAddr::PLAYBACK_1;
const TV: LogicalAddr = LogicalAddr::TV;
const OUR_PHYS: PhysAddr = PhysAddr(0x1000);
/// The name given to [`Adapter::open`].
const ADAPTER_OSD_NAME: &str = "vivid adapter";
/// An `Options::osd_name` different from [`ADAPTER_OSD_NAME`], to show
/// which of the two the TV gets.
const OPTIONS_OSD_NAME: &str = "vivid options";

/// How long to wait for anything that should happen "now". Generous: the
/// bus is slow (a 4-byte frame takes ~100 ms) and CI machines are slower.
const TIMEOUT: Duration = Duration::from_secs(5);

/// vivid's `hdmi_000_0_is_connected_to` control on the first HDMI input.
const DEFAULT_CONNECTED_TO_CTRL: u32 = 0x00f0_f071;
/// The "None" entry of that menu: nothing connected.
const DISCONNECT_VALUE: i32 = 1;

struct Env {
    tv: PathBuf,
    playback: PathBuf,
    hotplug: Option<Hotplug>,
}

struct Hotplug {
    video: PathBuf,
    ctrl: u32,
    connect: i32,
}

fn parse_int(s: &str) -> Option<i64> {
    match s.strip_prefix("0x") {
        Some(hex) => i64::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

fn env(test: &str) -> Option<Env> {
    let (Some(tv), Some(playback)) = (
        std::env::var_os("CEC_TEST_TV"),
        std::env::var_os("CEC_TEST_PLAYBACK"),
    ) else {
        assert!(
            std::env::var_os("CEC_TEST_REQUIRE").is_none(),
            "{test}: CEC_TEST_REQUIRE is set but CEC_TEST_TV/CEC_TEST_PLAYBACK are not"
        );
        eprintln!("{test}: skipped: set CEC_TEST_TV and CEC_TEST_PLAYBACK to run");
        return None;
    };
    let hotplug = match (
        std::env::var_os("CEC_TEST_VIDEO"),
        std::env::var("CEC_TEST_CONNECT"),
    ) {
        (Some(video), Ok(connect)) => Some(Hotplug {
            video: video.into(),
            ctrl: std::env::var("CEC_TEST_CTRL")
                .ok()
                .map(|s| parse_int(&s).expect("CEC_TEST_CTRL: not a number") as u32)
                .unwrap_or(DEFAULT_CONNECTED_TO_CTRL),
            connect: parse_int(&connect).expect("CEC_TEST_CONNECT: not a number") as i32,
        }),
        _ => None,
    };
    Some(Env {
        tv: tv.into(),
        playback: playback.into(),
        hotplug,
    })
}

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Records warnings per thread, for the tests that check one is logged.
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

/// Returns (and clears) the warnings logged on this thread so far.
fn take_warnings() -> Vec<String> {
    // Only these tests set a logger in the crate's test binary.
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}

fn lock_bus() -> MutexGuard<'static, ()> {
    BUS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// # Safety
/// `req` must be an ioctl that reads and/or writes exactly one `T`.
unsafe fn ioctl<T>(fd: RawFd, req: u32, arg: *mut T) -> io::Result<()> {
    if libc::ioctl(fd, req as _, arg) < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// A minimal TV on the TV adapter, driven with raw ioctls.
///
/// The fd is blocking, so `CEC_ADAP_S_LOG_ADDRS` returns once the address
/// is claimed and `CEC_TRANSMIT` once the frame was acked (or not).
struct Tv {
    file: File,
    /// The vendor ID the TV claimed with. If not `CEC_VENDOR_ID_NONE`, the
    /// TV claims its address again without one when dropped, so later tests
    /// find a plain TV.
    vendor_id: u32,
}

impl Drop for Tv {
    fn drop(&mut self) {
        if self.vendor_id != CEC_VENDOR_ID_NONE {
            if let Err(e) = self.try_claim(false, CEC_VENDOR_ID_NONE) {
                eprintln!("TV: could not restore vendor none: {e}");
            }
        }
    }
}

impl Tv {
    fn open(env: &Env) -> Tv {
        Tv::open_with(env, false)
    }

    /// [`open`](Self::open), but the TV claims its address with the given
    /// vendor ID: the kernel broadcasts it with `<Device Vendor ID>` and
    /// answers `<Give Device Vendor ID>` with it.
    fn open_vendor(env: &Env, vendor_id: u32) -> Tv {
        let mut tv = Tv::open_file(env);
        tv.vendor_id = vendor_id;
        tv.claim_vendor(false, vendor_id);
        tv
    }

    /// Opens the TV adapter; with `audio_system`, it claims logical address
    /// 5 as an audio system as well as 0, so that one emulator plays both
    /// (vivid gives each adapter up to four addresses).
    fn open_with(env: &Env, audio_system: bool) -> Tv {
        let tv = Tv::open_file(env);
        tv.claim(audio_system);
        tv
    }

    fn open_file(env: &Env) -> Tv {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&env.tv)
            .unwrap_or_else(|e| panic!("open {}: {e}", env.tv.display()));
        let tv = Tv {
            file,
            vendor_id: CEC_VENDOR_ID_NONE,
        };
        let mut mode = CEC_MODE_INITIATOR | CEC_MODE_FOLLOWER;
        // SAFETY: CEC_S_MODE takes a __u32.
        unsafe { ioctl(tv.fd(), CEC_S_MODE, &mut mode) }.expect("TV: set mode");
        tv
    }

    fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    /// Claims logical address 0 as a TV (and 5 as an audio system, with
    /// `audio_system`), starting from scratch so that the test doesn't
    /// depend on what an earlier run left configured.
    fn claim(&self, audio_system: bool) {
        self.claim_vendor(audio_system, CEC_VENDOR_ID_NONE);
    }

    /// [`claim`](Self::claim) with a vendor ID.
    fn claim_vendor(&self, audio_system: bool, vendor_id: u32) {
        self.try_claim(audio_system, vendor_id)
            .unwrap_or_else(|e| panic!("TV: {e}"));
    }

    fn try_claim(&self, audio_system: bool, vendor_id: u32) -> Result<(), String> {
        let mut none = CecLogAddrs::default();
        // SAFETY: CEC_ADAP_S_LOG_ADDRS reads and writes a struct cec_log_addrs.
        unsafe { ioctl(self.fd(), CEC_ADAP_S_LOG_ADDRS, &mut none) }
            .map_err(|e| format!("clear addrs: {e}"))?;
        let mut la = CecLogAddrs {
            log_addr: [CEC_LOG_ADDR_INVALID; 4],
            cec_version: CEC_OP_CEC_VERSION_1_4,
            num_log_addrs: 1,
            vendor_id,
            ..CecLogAddrs::default()
        };
        la.osd_name[..2].copy_from_slice(b"TV");
        la.primary_device_type[0] = CEC_OP_PRIM_DEVTYPE_TV;
        la.log_addr_type[0] = CEC_LOG_ADDR_TYPE_TV;
        la.all_device_types[0] = CEC_OP_ALL_DEVTYPE_TV;
        if audio_system {
            la.num_log_addrs = 2;
            la.primary_device_type[1] = CEC_OP_PRIM_DEVTYPE_AUDIOSYSTEM;
            la.log_addr_type[1] = CEC_LOG_ADDR_TYPE_AUDIOSYSTEM;
            la.all_device_types[1] = CEC_OP_ALL_DEVTYPE_AUDIOSYSTEM;
        }
        // SAFETY: as above. Blocking fd: returns when the claim is done.
        unsafe { ioctl(self.fd(), CEC_ADAP_S_LOG_ADDRS, &mut la) }
            .map_err(|e| format!("claim: {e}"))?;
        if la.log_addr[0] != 0 {
            return Err(format!("got logical address {}, want 0", la.log_addr[0]));
        }
        if audio_system && la.log_addr[1] != 5 {
            return Err(format!("got logical address {}, want 5", la.log_addr[1]));
        }
        Ok(())
    }

    /// Sends a message and waits for the bus result. Returns whether the
    /// destination acked it (always true for broadcasts that went out).
    fn transmit(&self, msg: &Message) -> bool {
        let mut cm = CecMsg::default();
        cm.len = msg.encode_into(&mut cm.msg).expect("encode") as u32;
        // SAFETY: CEC_TRANSMIT reads and writes a struct cec_msg.
        unsafe { ioctl(self.fd(), CEC_TRANSMIT, &mut cm) }
            .unwrap_or_else(|e| panic!("TV: transmit {msg}: {e}"));
        cm.tx_status & CEC_TX_STATUS_OK != 0
    }

    fn send(&self, op: Opcode, to: LogicalAddr, operands: &[u8]) {
        self.send_from(TV, op, to, operands);
    }

    /// [`send`](Self::send) from another of the emulator's addresses.
    fn send_from(&self, from: LogicalAddr, op: Opcode, to: LogicalAddr, operands: &[u8]) {
        let msg = Message::new(from, to, op, operands);
        assert!(self.transmit(&msg), "TV: {msg} was not acked");
    }

    /// Waits until `deadline` for one message; `None` on timeout.
    fn recv(&self, deadline: Instant) -> Option<Message> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let mut pfd = libc::pollfd {
                fd: self.fd(),
                events: libc::POLLIN | libc::POLLPRI,
                revents: 0,
            };
            let ms = remaining.as_millis().min(i32::MAX as u128) as i32;
            // SAFETY: one valid pollfd.
            let n = unsafe { libc::poll(&mut pfd, 1, ms) };
            if n < 0 {
                let e = io::Error::last_os_error();
                assert_eq!(e.kind(), io::ErrorKind::Interrupted, "TV: poll: {e}");
                continue;
            }
            if n == 0 {
                return None;
            }
            if pfd.revents & libc::POLLPRI != 0 {
                let mut ev = CecEvent::default();
                // SAFETY: CEC_DQEVENT reads and writes a struct cec_event.
                let _ = unsafe { ioctl(self.fd(), CEC_DQEVENT, &mut ev) };
            }
            if pfd.revents & libc::POLLIN != 0 {
                let mut cm = CecMsg::default();
                // SAFETY: CEC_RECEIVE reads and writes a struct cec_msg.
                unsafe { ioctl(self.fd(), CEC_RECEIVE, &mut cm) }.expect("TV: receive");
                if let Ok(m) = Message::decode(&cm.msg[..(cm.len as usize).min(16)]) {
                    return Some(m);
                }
            }
        }
    }

    /// Waits for a message with opcode `op` from `from`, skipping anything
    /// else (the kernel sends some traffic of its own).
    fn expect(&self, from: LogicalAddr, to: LogicalAddr, op: Opcode) -> Message {
        let deadline = Instant::now() + TIMEOUT;
        let mut skipped = Vec::new();
        while let Some(m) = self.recv(deadline) {
            if m.initiator == from && m.destination == to && m.opcode == Some(op) {
                return m;
            }
            skipped.push(m.to_string());
        }
        panic!("TV: no {op:?} {from}->{to} within {TIMEOUT:?}; saw {skipped:?}");
    }

    /// Waits for a message matching `pred`, skipping anything else.
    fn expect_where(&self, what: &str, mut pred: impl FnMut(&Message) -> bool) -> Message {
        let deadline = Instant::now() + TIMEOUT;
        let mut skipped = Vec::new();
        while let Some(m) = self.recv(deadline) {
            if pred(&m) {
                return m;
            }
            skipped.push(m.to_string());
        }
        panic!("TV: no {what} within {TIMEOUT:?}; saw {skipped:?}");
    }

    /// Discards whatever has arrived so far.
    fn drain(&self) {
        while self.recv(Instant::now()).is_some() {}
    }
}

/// Waits for an event matching `want`, skipping others.
fn expect_event(rx: &Receiver<Event>, want: Event) {
    let deadline = Instant::now() + TIMEOUT;
    let mut skipped = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(ev) if ev == want => return,
            Ok(ev) => skipped.push(ev),
            Err(RecvTimeoutError::Timeout) => {
                panic!("no {want:?} within {TIMEOUT:?}; saw {skipped:?}")
            }
            Err(RecvTimeoutError::Disconnected) => {
                panic!("event channel closed waiting for {want:?}; saw {skipped:?}")
            }
        }
    }
}

/// Waits until the device has handled everything that reached it before
/// now: messages are processed in order, so once it answers a fresh query
/// it has seen all earlier traffic.
fn sync(tv: &Tv) {
    tv.drain();
    tv.send(Opcode::GiveDevicePowerStatus, PLAYBACK, &[]);
    tv.expect(PLAYBACK, TV, Opcode::ReportPowerStatus);
}

/// Asserts the next event, with nothing in between.
fn next_event(rx: &Receiver<Event>, want: Event) {
    match rx.recv_timeout(TIMEOUT) {
        Ok(ev) => assert_eq!(ev, want),
        Err(e) => panic!("no {want:?} within {TIMEOUT:?}: {e}"),
    }
}

/// A [`Device`] on the playback adapter, run on a thread.
struct Player {
    device: Arc<Device<Adapter>>,
    events: Receiver<Event>,
    stop: StopToken,
    runner: Option<JoinHandle<Result<(), Error>>>,
}

impl Player {
    /// Opens the playback adapter with OSD name `name`, starts `run` on a
    /// device with `opts`, and waits until it is connected.
    fn start_with(env: &Env, name: &str, opts: Options) -> Player {
        let (device, events) = open_device_with(env, name, opts);
        let stop = StopToken::new();
        let runner = {
            let (device, stop) = (device.clone(), stop.clone());
            std::thread::spawn(move || device.run(&stop))
        };
        let p = Player {
            device,
            events,
            stop,
            runner: Some(runner),
        };
        expect_event(&p.events, Event::Connected);
        p
    }

    fn finish(mut self) -> Result<(), Error> {
        self.stop.stop();
        self.runner.take().unwrap().join().unwrap()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.stop();
        if let Some(r) = self.runner.take() {
            let _ = r.join();
        }
    }
}

fn open_device(env: &Env) -> (Arc<Device<Adapter>>, Receiver<Event>) {
    open_device_with(env, ADAPTER_OSD_NAME, Options::default())
}

fn open_device_with(
    env: &Env,
    name: &str,
    opts: Options,
) -> (Arc<Device<Adapter>>, Receiver<Event>) {
    let adapter = Adapter::open(&env.playback, name)
        .unwrap_or_else(|e| panic!("open {}: {e}", env.playback.display()));
    let (tx, rx) = mpsc::channel();
    (Arc::new(Device::new(adapter, opts, tx)), rx)
}

/// Brings up the TV and a running player, and clears out the traffic the
/// address claims produced.
fn setup(test: &str) -> Option<(MutexGuard<'static, ()>, Env, Tv, Player)> {
    setup_with(test, ADAPTER_OSD_NAME, Options::default())
}

/// [`setup`] with the given adapter name and options.
fn setup_with(
    test: &str,
    name: &str,
    opts: Options,
) -> Option<(MutexGuard<'static, ()>, Env, Tv, Player)> {
    let env = env(test)?;
    let guard = lock_bus();
    // A failed hotplug test could have left the output unplugged.
    if let Some(h) = &env.hotplug {
        set_connected(h, h.connect);
    }
    let tv = Tv::open(&env);
    let player = Player::start_with(&env, name, opts);
    tv.drain();
    Some((guard, env, tv, player))
}

/// Asks the playback device for its OSD name and returns every
/// `<Set OSD Name>` it sent before answering a following power status
/// query (so a second, duplicate reply would show up).
fn ask_osd_names(tv: &Tv) -> Vec<Vec<u8>> {
    tv.send(Opcode::GiveOsdName, PLAYBACK, &[]);
    tv.send(Opcode::GiveDevicePowerStatus, PLAYBACK, &[]);
    let deadline = Instant::now() + TIMEOUT;
    let mut names = Vec::new();
    loop {
        let m = tv.recv(deadline).expect("no <Report Power Status>");
        match m.opcode {
            Some(Opcode::SetOsdName) if m.initiator == PLAYBACK => names.push(m.operands),
            Some(Opcode::ReportPowerStatus) if m.initiator == PLAYBACK => break,
            _ => {}
        }
    }
    names
}

/// Sets the TV input's `is_connected_to` control (vivid hotplug).
fn set_connected(h: &Hotplug, value: i32) {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&h.video)
        .unwrap_or_else(|e| panic!("open {}: {e}", h.video.display()));
    let mut c = V4l2Control { id: h.ctrl, value };
    // SAFETY: VIDIOC_S_CTRL reads and writes a struct v4l2_control.
    unsafe { ioctl(f.as_raw_fd(), VIDIOC_S_CTRL, &mut c) }
        .unwrap_or_else(|e| panic!("VIDIOC_S_CTRL {:#x}={value}: {e}", h.ctrl));
}

/// Plugs the output back in when dropped, so a failing hotplug test
/// doesn't break the ones after it.
struct Replug<'a>(&'a Hotplug);

impl Drop for Replug<'_> {
    fn drop(&mut self) {
        set_connected(self.0, self.0.connect);
    }
}

#[test]
fn vivid_claims_playback_address() {
    let Some((_bus, _env, _tv, p)) = setup("vivid_claims_playback_address") else {
        return;
    };
    assert_eq!(
        p.device.state(),
        State {
            phys: OUR_PHYS,
            logical: PLAYBACK,
        }
    );
    p.finish().unwrap();
}

#[test]
fn vivid_answers_queries() {
    let Some((_bus, _env, tv, p)) = setup("vivid_answers_queries") else {
        return;
    };

    // In follower mode the kernel CEC core answers <Give OSD Name> itself,
    // with the name given at claim time, and doesn't pass the query on:
    // exactly one reply, carrying the adapter's name.
    assert_eq!(ask_osd_names(&tv), [ADAPTER_OSD_NAME.as_bytes()]);

    tv.send(Opcode::GiveDevicePowerStatus, PLAYBACK, &[]);
    let m = tv.expect(PLAYBACK, TV, Opcode::ReportPowerStatus);
    assert_eq!(m.operands, [0x00], "power status: on");

    // <Menu Request> "query"
    tv.send(Opcode::MenuRequest, PLAYBACK, &[0x02]);
    let m = tv.expect(PLAYBACK, TV, Opcode::MenuStatus);
    assert_eq!(m.operands, [0x00], "menu state: activated");

    // Answered by the kernel CEC core, not by us; checks that the core's
    // view of our address is right.
    tv.send(Opcode::GivePhysicalAddr, PLAYBACK, &[]);
    let m = tv.expect(PLAYBACK, LogicalAddr::BROADCAST, Opcode::ReportPhysicalAddr);
    assert_eq!(m.operands, [0x10, 0x00, 0x04], "1.0.0.0, playback device");

    p.finish().unwrap();
}

/// The device takes its OSD name from the adapter, so the name it reports
/// is the one the TV sees.
#[test]
fn vivid_osd_name_from_adapter() {
    let Some((_bus, _env, tv, p)) = setup("vivid_osd_name_from_adapter") else {
        return;
    };
    assert_eq!(p.device.transport().osd_name(), ADAPTER_OSD_NAME);
    assert_eq!(p.device.osd_name(), ADAPTER_OSD_NAME);
    assert_eq!(ask_osd_names(&tv), [ADAPTER_OSD_NAME.as_bytes()]);
    p.finish().unwrap();
}

/// An `Options::osd_name` that differs from the adapter's is overridden
/// (the TV sees the adapter's) and logged.
#[test]
fn vivid_osd_name_mismatch() {
    take_warnings();
    let opts = Options::default().with_osd_name(OPTIONS_OSD_NAME);
    // Device::new runs on this thread, so its warning lands in this
    // thread's capture.
    let Some((_bus, _env, tv, p)) = setup_with("vivid_osd_name_mismatch", ADAPTER_OSD_NAME, opts)
    else {
        return;
    };
    let warnings = take_warnings();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("the TV sees the adapter's")
                && w.contains(ADAPTER_OSD_NAME)
                && w.contains(OPTIONS_OSD_NAME)),
        "no mismatch warning; got {warnings:?}"
    );
    assert_eq!(p.device.osd_name(), ADAPTER_OSD_NAME);
    assert_eq!(ask_osd_names(&tv), [ADAPTER_OSD_NAME.as_bytes()]);
    p.finish().unwrap();
}

/// With no name the adapter claims "Linux" (with an empty name the kernel
/// would feature-abort `<Give OSD Name>`).
#[test]
fn vivid_osd_name_default() {
    let Some((_bus, _env, tv, p)) = setup_with("vivid_osd_name_default", "", Options::default())
    else {
        return;
    };
    assert_eq!(p.device.transport().osd_name(), "Linux");
    assert_eq!(p.device.osd_name(), "Linux");
    assert_eq!(ask_osd_names(&tv), [b"Linux".as_slice()]);
    p.finish().unwrap();
}

#[test]
fn vivid_remote_keys() {
    let Some((_bus, _env, tv, p)) = setup("vivid_remote_keys") else {
        return;
    };
    tv.send(Opcode::UserControlPressed, PLAYBACK, &[Key::Up.code()]);
    next_event(
        &p.events,
        Event::Key {
            key: Key::Up,
            pressed: true,
        },
    );
    tv.send(Opcode::UserControlReleased, PLAYBACK, &[]);
    next_event(
        &p.events,
        Event::Key {
            key: Key::Up,
            pressed: false,
        },
    );
    // A different key without a release releases the first.
    tv.send(Opcode::UserControlPressed, PLAYBACK, &[Key::Select.code()]);
    tv.send(Opcode::UserControlPressed, PLAYBACK, &[Key::Down.code()]);
    tv.send(Opcode::UserControlReleased, PLAYBACK, &[]);
    for (key, pressed) in [
        (Key::Select, true),
        (Key::Select, false),
        (Key::Down, true),
        (Key::Down, false),
    ] {
        next_event(&p.events, Event::Key { key, pressed });
    }
    p.finish().unwrap();
}

#[test]
fn vivid_active_source_tracking() {
    let Some((_bus, _env, tv, p)) = setup("vivid_active_source_tracking") else {
        return;
    };
    let bc = LogicalAddr::BROADCAST;

    // The TV selects our input.
    tv.send(Opcode::SetStreamPath, bc, &[0x10, 0x00]);
    next_event(&p.events, Event::ActiveSource);
    let m = tv.expect(PLAYBACK, bc, Opcode::ActiveSource);
    assert_eq!(m.operands, [0x10, 0x00]);
    assert!(p.device.is_active());

    // Another source (sent by the TV on its behalf) takes over.
    tv.send(Opcode::ActiveSource, bc, &[0x20, 0x00]);
    next_event(&p.events, Event::InactiveSource);
    assert!(!p.device.is_active());

    // A switch routes to us, then away again.
    tv.send(Opcode::RoutingChange, bc, &[0x20, 0x00, 0x10, 0x00]);
    next_event(&p.events, Event::ActiveSource);
    tv.send(Opcode::RoutingChange, bc, &[0x10, 0x00, 0x30, 0x00]);
    next_event(&p.events, Event::InactiveSource);

    // <Request Active Source> is only answered while active.
    tv.drain();
    tv.send(Opcode::SetStreamPath, bc, &[0x10, 0x00]);
    next_event(&p.events, Event::ActiveSource);
    tv.expect(PLAYBACK, bc, Opcode::ActiveSource);
    tv.send(Opcode::RequestActiveSource, bc, &[]);
    let m = tv.expect(PLAYBACK, bc, Opcode::ActiveSource);
    assert_eq!(m.operands, [0x10, 0x00]);

    p.finish().unwrap();
}

#[test]
fn vivid_standby_from_tv() {
    let Some((_bus, _env, tv, p)) = setup("vivid_standby_from_tv") else {
        return;
    };
    tv.send(Opcode::Standby, PLAYBACK, &[]);
    next_event(&p.events, Event::Standby);
    tv.send(Opcode::Standby, LogicalAddr::BROADCAST, &[]);
    next_event(&p.events, Event::Standby);
    p.finish().unwrap();
}

#[test]
fn vivid_one_touch_play_and_standby_tv() {
    let Some((_bus, _env, tv, p)) = setup("vivid_one_touch_play_and_standby_tv") else {
        return;
    };
    p.device.one_touch_play();
    tv.expect(PLAYBACK, TV, Opcode::ImageViewOn);
    let m = tv.expect(PLAYBACK, LogicalAddr::BROADCAST, Opcode::ActiveSource);
    assert_eq!(m.operands, [0x10, 0x00]);
    next_event(&p.events, Event::ActiveSource);

    p.device.standby_tv();
    tv.expect(PLAYBACK, TV, Opcode::Standby);
    // The kernel reports the result of our own <Standby> on the receive
    // queue; it must not be taken for a <Standby> from the bus. A round
    // trip through the device makes sure it has processed the echo.
    sync(&tv);
    let evs: Vec<Event> = p.events.try_iter().collect();
    assert!(evs.is_empty(), "standby_tv produced events: {evs:?}");
    assert!(p.device.is_active(), "standby_tv made us inactive");
    p.finish().unwrap();
}

/// Expects the pressed/released pair a volume method sends.
fn expect_volume_key(tv: &Tv, to: LogicalAddr, key: Key) {
    let m = tv.expect(PLAYBACK, to, Opcode::UserControlPressed);
    assert_eq!(m.operands, [key.code()], "{m}");
    let m = tv.expect(PLAYBACK, to, Opcode::UserControlReleased);
    assert_eq!(m.operands, [], "{m}");
}

#[test]
fn vivid_volume_keys_to_tv() {
    let Some((_bus, _env, tv, p)) = setup("vivid_volume_keys_to_tv") else {
        return;
    };
    // Nothing answered the <Give System Audio Mode Status> sent on connect.
    assert!(!p.device.audio_system_present());
    p.device.volume_up();
    expect_volume_key(&tv, TV, Key::VolumeUp);
    p.device.volume_down();
    expect_volume_key(&tv, TV, Key::VolumeDown);
    p.device.mute();
    expect_volume_key(&tv, TV, Key::Mute);
    // The kernel echoes our own frames back; they must not become key
    // events.
    sync(&tv);
    let evs: Vec<Event> = p.events.try_iter().collect();
    assert!(evs.is_empty(), "volume keys produced events: {evs:?}");
    p.finish().unwrap();
}

/// The TV adapter also claims logical address 5 as an audio system, which
/// answers the device's `<Give System Audio Mode Status>`; volume keys
/// then go to address 5.
#[test]
fn vivid_volume_keys_to_audio_system() {
    let Some(env) = env("vivid_volume_keys_to_audio_system") else {
        return;
    };
    let _bus = lock_bus();
    if let Some(h) = &env.hotplug {
        set_connected(h, h.connect);
    }
    let tv = Tv::open_with(&env, true);
    let p = Player::start_with(&env, ADAPTER_OSD_NAME, Options::default());
    let audio = LogicalAddr::AUDIO_SYSTEM;
    tv.expect(PLAYBACK, audio, Opcode::GiveSystemAudioModeStatus);
    tv.send_from(audio, Opcode::SystemAudioModeStatus, PLAYBACK, &[0x01]);
    sync(&tv);
    assert!(p.device.audio_system_present());

    p.device.volume_up();
    expect_volume_key(&tv, audio, Key::VolumeUp);
    p.device.mute();
    expect_volume_key(&tv, audio, Key::Mute);
    p.finish().unwrap();

    // The TV only: a new device doesn't see address 5.
    tv.claim(false);
    let p = Player::start_with(&env, ADAPTER_OSD_NAME, Options::default());
    sync(&tv);
    assert!(!p.device.audio_system_present());
    p.device.volume_down();
    expect_volume_key(&tv, TV, Key::VolumeDown);
    p.finish().unwrap();
}

#[test]
fn vivid_feature_abort() {
    let Some((_bus, _env, tv, p)) = setup("vivid_feature_abort") else {
        return;
    };
    // <Tuner Step Increment>: not something a playback device handles.
    let op = Opcode::from_code(0x05);
    assert!(matches!(op, Opcode::Other(_)));
    tv.send(op, PLAYBACK, &[]);
    let m = tv.expect(PLAYBACK, TV, Opcode::FeatureAbort);
    assert_eq!(m.operands, [0x05, 0x00], "unrecognized opcode");
    p.finish().unwrap();
}

/// The playback adapter's claimed logical addresses, as a bitmask.
fn playback_log_addr_mask(env: &Env) -> u16 {
    let f = File::open(&env.playback)
        .unwrap_or_else(|e| panic!("open {}: {e}", env.playback.display()));
    let mut la = CecLogAddrs::default();
    // SAFETY: CEC_ADAP_G_LOG_ADDRS writes a struct cec_log_addrs.
    unsafe { ioctl(f.as_raw_fd(), CEC_ADAP_G_LOG_ADDRS, &mut la) }.expect("playback: get addrs");
    la.log_addr_mask
}

/// `read_phys_addr` reads each side's physical address without claiming
/// anything: the playback adapter, unconfigured first, stays unconfigured.
/// The unplugged case is in [`vivid_hotplug`], which waits for the link to
/// settle after replugging.
#[test]
fn vivid_read_phys_addr() {
    let Some(env) = env("vivid_read_phys_addr") else {
        return;
    };
    let _bus = lock_bus();
    if let Some(h) = &env.hotplug {
        set_connected(h, h.connect);
    }
    let _tv = Tv::open(&env);
    // Unconfigure the playback adapter, which an earlier test may have left
    // with a claimed address.
    {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&env.playback)
            .unwrap_or_else(|e| panic!("open {}: {e}", env.playback.display()));
        let mut none = CecLogAddrs::default();
        // SAFETY: CEC_ADAP_S_LOG_ADDRS reads and writes a struct cec_log_addrs.
        unsafe { ioctl(f.as_raw_fd(), CEC_ADAP_S_LOG_ADDRS, &mut none) }
            .expect("playback: clear addrs");
    }
    assert_eq!(playback_log_addr_mask(&env), 0);

    assert_eq!(crate::read_phys_addr(&env.tv).unwrap(), PhysAddr(0x0000));
    assert_eq!(crate::read_phys_addr(&env.playback).unwrap(), OUR_PHYS);
    assert_eq!(
        playback_log_addr_mask(&env),
        0,
        "read_phys_addr claimed a logical address"
    );
}

#[test]
fn vivid_hotplug() {
    let Some((_bus, env, _tv, p)) = setup("vivid_hotplug") else {
        return;
    };
    let Some(h) = &env.hotplug else {
        eprintln!("vivid_hotplug: skipped: set CEC_TEST_VIDEO and CEC_TEST_CONNECT to run");
        return;
    };
    let replug = Replug(h);
    set_connected(h, DISCONNECT_VALUE);
    next_event(&p.events, Event::Disconnected);
    assert_eq!(p.device.state().phys, PhysAddr::INVALID);
    assert_eq!(
        crate::read_phys_addr(&env.playback).unwrap(),
        PhysAddr::INVALID
    );

    drop(replug);
    next_event(&p.events, Event::Connected);
    assert_eq!(
        p.device.state(),
        State {
            phys: OUR_PHYS,
            logical: PLAYBACK,
        }
    );
    assert_eq!(crate::read_phys_addr(&env.playback).unwrap(), OUR_PHYS);
    p.finish().unwrap();
}

/// Opening the adapter while no sink is connected: the kernel accepts the
/// logical address configuration and claims it once a sink appears.
#[test]
fn vivid_open_while_unplugged() {
    let Some(env) = env("vivid_open_while_unplugged") else {
        return;
    };
    let Some(h) = &env.hotplug else {
        eprintln!("vivid_open_while_unplugged: skipped: set CEC_TEST_VIDEO and CEC_TEST_CONNECT");
        return;
    };
    let _bus = lock_bus();
    let replug = Replug(h);
    set_connected(h, DISCONNECT_VALUE);
    let (device, events) = open_device(&env);
    assert_eq!(device.state().phys, PhysAddr::INVALID);
    let stop = StopToken::new();
    let runner = {
        let (device, stop) = (device.clone(), stop.clone());
        std::thread::spawn(move || device.run(&stop))
    };
    drop(replug);
    expect_event(&events, Event::Connected);
    assert_eq!(
        device.state(),
        State {
            phys: OUR_PHYS,
            logical: PLAYBACK,
        }
    );
    stop.stop();
    runner.join().unwrap().unwrap();
}

#[test]
fn vivid_stop_token() {
    let Some((_bus, _env, _tv, p)) = setup("vivid_stop_token") else {
        return;
    };
    let start = Instant::now();
    p.finish().unwrap();
    let took = start.elapsed();
    assert!(
        took < POLL_INTERVAL + Duration::from_millis(250),
        "run took {took:?} to stop"
    );
}

// TV brands: the vendor quirks, ported from the Go library's
// vivid_vendor_linux_test.go. The TV emulator claims its address with a
// vendor ID, so the kernel on the TV's adapter answers the device's
// `<Give Device Vendor ID>` with it.

/// How long [`RestorePlayback`] keeps trying.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(10);

/// [`setup`] with a TV that claims `vendor_id`.
fn setup_vendor(
    test: &str,
    vendor_id: u32,
    opts: Options,
) -> Option<(MutexGuard<'static, ()>, Env, Tv, Player)> {
    let env = env(test)?;
    let guard = lock_bus();
    if let Some(h) = &env.hotplug {
        set_connected(h, h.connect);
    }
    let tv = Tv::open_vendor(&env, vendor_id);
    let player = Player::start_with(&env, ADAPTER_OSD_NAME, opts);
    Some((guard, env, tv, player))
}

/// Waits until the device has learned the TV's vendor ID.
fn wait_tv_vendor(p: &Player, want: u32) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(v) = p.device.tv_vendor_id() {
            assert_eq!(v, want, "tv_vendor_id() = {v:#x}, want {want:#x}");
            return;
        }
        assert!(
            Instant::now() < deadline,
            "TV vendor not known within {TIMEOUT:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// [`sync`] with the device at logical address `at`.
fn sync_at(tv: &Tv, at: LogicalAddr) {
    tv.drain();
    tv.send(Opcode::GiveDevicePowerStatus, at, &[]);
    tv.expect(at, TV, Opcode::ReportPowerStatus);
}

/// The playback adapter's configuration, through a second file handle.
fn playback_log_addrs_now(env: &Env) -> CecLogAddrs {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&env.playback)
        .unwrap_or_else(|e| panic!("open {}: {e}", env.playback.display()));
    let mut la = CecLogAddrs::default();
    // SAFETY: CEC_ADAP_G_LOG_ADDRS writes a struct cec_log_addrs.
    unsafe { ioctl(f.as_raw_fd(), CEC_ADAP_G_LOG_ADDRS, &mut la) }.expect("playback: get addrs");
    la
}

/// When dropped, leaves the playback adapter claimed as logical address 4
/// with no vendor ID, the configuration `Adapter::open` asks for. Claiming
/// right after an address was dropped can find vivid still answering polls
/// for it, so the claim falls back to the next playback address (8): claim
/// again until it lands on 4. The kernel refuses with `EBUSY` while it is
/// still claiming; that is retried too. The fd is blocking, so
/// `CEC_ADAP_S_LOG_ADDRS` waits for each claim. (Go's `restorePlayback`.)
struct RestorePlayback(PathBuf);

impl RestorePlayback {
    fn restore(&self) -> Result<(), String> {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.0)
            .map_err(|e| format!("open {}: {e}", self.0.display()))?;
        let fd = f.as_raw_fd();
        let deadline = Instant::now() + RESTORE_TIMEOUT;
        loop {
            let mut cur = CecLogAddrs::default();
            // SAFETY: CEC_ADAP_G_LOG_ADDRS writes a struct cec_log_addrs.
            unsafe { ioctl(fd, CEC_ADAP_G_LOG_ADDRS, &mut cur) }
                .map_err(|e| format!("get log addrs: {e}"))?;
            if cur.num_log_addrs == 1
                && cur.log_addr[0] == PLAYBACK.get()
                && cur.vendor_id == CEC_VENDOR_ID_NONE
            {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "could not restore logical address 4 with no vendor ID (have {}, vendor {:#x})",
                    cur.log_addr[0], cur.vendor_id
                ));
            }
            let mut none = CecLogAddrs::default();
            let mut la = CecLogAddrs {
                log_addr: [CEC_LOG_ADDR_INVALID; 4],
                cec_version: CEC_OP_CEC_VERSION_1_4,
                num_log_addrs: 1,
                vendor_id: CEC_VENDOR_ID_NONE,
                flags: CEC_LOG_ADDRS_FL_ALLOW_UNREG_FALLBACK,
                ..CecLogAddrs::default()
            };
            la.osd_name[..ADAPTER_OSD_NAME.len()].copy_from_slice(ADAPTER_OSD_NAME.as_bytes());
            la.primary_device_type[0] = CEC_OP_PRIM_DEVTYPE_PLAYBACK;
            la.log_addr_type[0] = CEC_LOG_ADDR_TYPE_PLAYBACK;
            la.all_device_types[0] = CEC_OP_ALL_DEVTYPE_PLAYBACK;
            // SAFETY: CEC_ADAP_S_LOG_ADDRS reads and writes a struct cec_log_addrs.
            let r = unsafe { ioctl(fd, CEC_ADAP_S_LOG_ADDRS, &mut none) }
                .and_then(|()| unsafe { ioctl(fd, CEC_ADAP_S_LOG_ADDRS, &mut la) });
            match r {
                Ok(()) => {}
                Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {}
                Err(e) => return Err(format!("set log addrs: {e}")),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for RestorePlayback {
    fn drop(&mut self) {
        if let Err(e) = self.restore() {
            if std::thread::panicking() {
                eprintln!("playback: {e}");
            } else {
                panic!("playback: {e}");
            }
        }
    }
}

/// The device asks for the TV's vendor on connect and learns it.
#[test]
fn vivid_tv_vendor_id() {
    let Some((_bus, _env, tv, p)) =
        setup_vendor("vivid_tv_vendor_id", VENDOR_LG, Options::default())
    else {
        return;
    };
    wait_tv_vendor(&p, VENDOR_LG);
    sync(&tv);
    p.finish().unwrap();
}

/// With no vendor ID the TV's kernel feature-aborts the query, and the
/// vendor stays unknown.
#[test]
fn vivid_tv_vendor_none() {
    let Some((_bus, _env, tv, p)) = setup("vivid_tv_vendor_none") else {
        return;
    };
    // The query and the TV kernel's Feature Abort are both done by the
    // time a second round trip completes.
    sync(&tv);
    sync(&tv);
    assert_eq!(p.device.tv_vendor_id(), None);
    p.finish().unwrap();
}

#[test]
fn vivid_toshiba_keys() {
    let Some((_bus, _env, tv, p)) =
        setup_vendor("vivid_toshiba_keys", VENDOR_TOSHIBA, Options::default())
    else {
        return;
    };
    for (code, key) in [(0x10, Key::TOP_MENU), (0x11, Key::DVD_MENU)] {
        tv.send(
            Opcode::VendorCommandWithId,
            PLAYBACK,
            &[0x00, 0x00, 0x39, 0x44, code],
        );
        expect_event(&p.events, Event::Key { key, pressed: true });
        tv.send(
            Opcode::VendorCommandWithId,
            PLAYBACK,
            &[0x00, 0x00, 0x39, 0x45],
        );
        expect_event(
            &p.events,
            Event::Key {
                key,
                pressed: false,
            },
        );
    }
    p.finish().unwrap();
}

#[test]
fn vivid_lg_simplink() {
    let Some((_bus, _env, tv, p)) =
        setup_vendor("vivid_lg_simplink", VENDOR_LG, Options::default())
    else {
        return;
    };
    wait_tv_vendor(&p, VENDOR_LG);

    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x01]);
    let m = tv.expect(PLAYBACK, TV, Opcode::VendorCommand);
    assert_eq!(m.operands, [0x02, 0x05], "SimpLink init ack");

    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x04, 0x01]);
    let m = tv.expect(PLAYBACK, TV, Opcode::VendorCommand);
    assert_eq!(m.operands, [0x05, 0x01], "SimpLink device mode");

    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x03, 0x00]);
    let m = tv.expect(PLAYBACK, LogicalAddr::BROADCAST, Opcode::ActiveSource);
    assert_eq!(
        m.operands,
        OUR_PHYS.to_operands(),
        "Active Source after power on"
    );
    expect_event(&p.events, Event::ActiveSource);
    p.finish().unwrap();
}

#[test]
fn vivid_panasonic_capabilities() {
    let Some((_bus, _env, tv, p)) = setup_vendor(
        "vivid_panasonic_capabilities",
        VENDOR_PANASONIC,
        Options::default(),
    ) else {
        return;
    };
    wait_tv_vendor(&p, VENDOR_PANASONIC);
    let caps = [
        0x10, 0x02, 0xff, 0xff, 0x00, 0x05, 0x05, 0x45, 0x55, 0x5c, 0x58, 0x32,
    ];

    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x10, 0x01, 0x05]);
    let m = tv.expect(PLAYBACK, TV, Opcode::VendorCommand);
    assert_eq!(m.operands, caps, "Panasonic capabilities");

    tv.send(
        Opcode::VendorCommandWithId,
        LogicalAddr::BROADCAST,
        &[0x00, 0x80, 0x45, 0x20, 0x00],
    );
    let m = tv.expect(PLAYBACK, TV, Opcode::VendorCommand);
    assert_eq!(m.operands, caps, "Panasonic capabilities after power-up");
    p.finish().unwrap();
}

/// With a TV of another brand the same vendor commands get no answer.
#[test]
fn vivid_vendor_commands_ignored_for_other_tvs() {
    let Some((_bus, _env, tv, p)) = setup_vendor(
        "vivid_vendor_commands_ignored_for_other_tvs",
        VENDOR_SAMSUNG,
        Options::default(),
    ) else {
        return;
    };
    wait_tv_vendor(&p, VENDOR_SAMSUNG);
    tv.drain();
    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x01]);
    tv.send(Opcode::VendorCommand, PLAYBACK, &[0x10, 0x01, 0x05]);
    tv.send(Opcode::GiveDevicePowerStatus, PLAYBACK, &[]);
    tv.expect_where("<Report Power Status> (sync)", |m| {
        if m.initiator == PLAYBACK
            && matches!(
                m.opcode,
                Some(Opcode::VendorCommand) | Some(Opcode::FeatureAbort)
            )
        {
            panic!("answered a vendor command for a Samsung TV: {m}");
        }
        m.initiator == PLAYBACK && m.opcode == Some(Opcode::ReportPowerStatus)
    });
    p.finish().unwrap();
}

/// `match_tv_vendor`: the playback adapter re-claims its address with the
/// TV's vendor ID, which the kernel then broadcasts, without the device
/// reporting a disconnect.
#[test]
fn vivid_match_tv_vendor() {
    let Some(env) = env("vivid_match_tv_vendor") else {
        return;
    };
    let _bus = lock_bus();
    if let Some(h) = &env.hotplug {
        set_connected(h, h.connect);
    }
    let tv = Tv::open_vendor(&env, VENDOR_LG);
    // Locals drop in reverse order: this runs after the player stops and
    // before the TV claims its address again without a vendor ID.
    let _restore = RestorePlayback(env.playback.clone());
    let p = Player::start_with(
        &env,
        ADAPTER_OSD_NAME,
        Options::default().with_match_tv_vendor(true),
    );

    // The kernel broadcasts <Device Vendor ID> once it has claimed the
    // address again. vivid may hand out the next playback address (8) on a
    // claim made right after 4 was dropped.
    let lg = [0x00, 0xe0, 0x91];
    let m = tv.expect_where("<Device Vendor ID> from the playback device", |m| {
        m.initiator != TV
            && m.destination == LogicalAddr::BROADCAST
            && m.opcode == Some(Opcode::DeviceVendorId)
            && m.operands == lg
    });
    let la = playback_log_addrs_now(&env);
    assert!(
        la.vendor_id == VENDOR_LG && la.num_log_addrs == 1 && la.log_addr[0] == m.initiator.get(),
        "playback log addrs: vendor {:#x}, {} addresses, first {}; want LG at {}",
        la.vendor_id,
        la.num_log_addrs,
        la.log_addr[0],
        m.initiator
    );

    // The device carries on at its (possibly new) address.
    let deadline = Instant::now() + TIMEOUT;
    while p.device.state().logical != m.initiator {
        assert!(
            Instant::now() < deadline,
            "adapter state {:?}, want logical {}",
            p.device.state(),
            m.initiator
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    sync_at(&tv, m.initiator);
    for ev in p.events.try_iter() {
        assert!(
            !matches!(ev, Event::Connected | Event::Disconnected),
            "re-claim reported {ev:?}"
        );
    }
    assert_eq!(p.device.tv_vendor_id(), Some(VENDOR_LG));
    // And the LG handshake now reaches it.
    tv.send(Opcode::VendorCommand, m.initiator, &[0x01]);
    let ack = tv.expect(m.initiator, TV, Opcode::VendorCommand);
    assert_eq!(ack.operands, [0x02, 0x05], "SimpLink init ack");
    p.finish().unwrap();
}

#[cfg(feature = "tokio")]
mod tokio_tests {
    use super::*;
    use tokio::task::AbortHandle;

    /// A [`Device::run_async`] on a current-thread runtime of its own
    /// thread. Only uses the tokio features the crate already enables.
    struct AsyncPlayer {
        device: Arc<Device<Adapter>>,
        events: Receiver<Event>,
        abort: AbortHandle,
        thread: Option<JoinHandle<Result<Result<(), Error>, tokio::task::JoinError>>>,
    }

    impl AsyncPlayer {
        /// Opens the device, calls `before` with it, then starts
        /// `run_async` and waits for it to report the connection.
        fn start(env: &Env, before: impl FnOnce(&Device<Adapter>)) -> AsyncPlayer {
            let (device, events) = open_device(env);
            before(&device);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .build()
                .unwrap();
            let (abort_tx, abort_rx) = mpsc::channel();
            let d = device.clone();
            let thread = std::thread::spawn(move || {
                rt.block_on(async move {
                    let task = tokio::spawn(async move { d.run_async().await });
                    abort_tx.send(task.abort_handle()).unwrap();
                    task.await
                })
            });
            let abort = abort_rx.recv().unwrap();
            let p = AsyncPlayer {
                device,
                events,
                abort,
                thread: Some(thread),
            };
            expect_event(&p.events, Event::Connected);
            p
        }

        /// Stops `run_async` and checks it hadn't returned early.
        fn finish(mut self) {
            self.abort.abort();
            match self.thread.take().unwrap().join().unwrap() {
                Err(e) if e.is_cancelled() => {}
                other => panic!("run_async ended on its own: {other:?}"),
            }
        }
    }

    impl Drop for AsyncPlayer {
        fn drop(&mut self) {
            self.abort.abort();
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    #[test]
    fn vivid_run_async_messages() {
        let Some(env) = env("vivid_run_async_messages") else {
            return;
        };
        let _bus = lock_bus();
        if let Some(h) = &env.hotplug {
            set_connected(h, h.connect);
        }
        let tv = Tv::open(&env);
        // Queue several messages (and the claim's state changes) before
        // run_async starts: they are all ready at its first wakeup, so it
        // must drain them all before clearing the edge-triggered
        // readiness, or the rest would sit unread with no further wakeup.
        let p = AsyncPlayer::start(&env, |device| {
            let deadline = Instant::now() + TIMEOUT;
            while !device.state().is_connected() {
                assert!(Instant::now() < deadline, "playback never claimed");
                std::thread::sleep(Duration::from_millis(10));
            }
            tv.drain();
            // Answered by Device, not by the kernel.
            for _ in 0..3 {
                tv.send(Opcode::GiveDevicePowerStatus, PLAYBACK, &[]);
            }
        });
        assert!(p.device.state().is_connected());
        for _ in 0..3 {
            let m = tv.expect(PLAYBACK, TV, Opcode::ReportPowerStatus);
            assert_eq!(m.operands, [0x00]);
        }

        // And messages arriving while it waits.
        tv.send(Opcode::UserControlPressed, PLAYBACK, &[Key::Play.code()]);
        tv.send(Opcode::UserControlReleased, PLAYBACK, &[]);
        next_event(
            &p.events,
            Event::Key {
                key: Key::Play,
                pressed: true,
            },
        );
        next_event(
            &p.events,
            Event::Key {
                key: Key::Play,
                pressed: false,
            },
        );

        // Our own transmits' results must not come back as events here
        // either (run_async drains the same receive queue).
        p.device.one_touch_play();
        next_event(&p.events, Event::ActiveSource);
        p.device.standby_tv();
        tv.expect(PLAYBACK, TV, Opcode::Standby);
        sync(&tv);
        let evs: Vec<Event> = p.events.try_iter().collect();
        assert!(evs.is_empty(), "own transmits produced events: {evs:?}");
        assert!(p.device.is_active());
        p.finish();
    }

    /// A hotplug produces only a state-change event (`POLLPRI`, tokio's
    /// PRIORITY readiness) on the playback adapter while unplugged: no
    /// message arrives to wake `run_async` up for it.
    #[test]
    fn vivid_run_async_hotplug() {
        let Some(env) = env("vivid_run_async_hotplug") else {
            return;
        };
        let Some(h) = &env.hotplug else {
            eprintln!("vivid_run_async_hotplug: skipped: set CEC_TEST_VIDEO and CEC_TEST_CONNECT");
            return;
        };
        let _bus = lock_bus();
        set_connected(h, h.connect);
        let p = AsyncPlayer::start(&env, |_| {});
        // No TV is opened here, so nobody sends us messages.
        let replug = Replug(h);
        set_connected(h, DISCONNECT_VALUE);
        next_event(&p.events, Event::Disconnected);
        drop(replug);
        next_event(&p.events, Event::Connected);
        // And again, to check readiness was re-armed after the first round.
        let replug = Replug(h);
        set_connected(h, DISCONNECT_VALUE);
        next_event(&p.events, Event::Disconnected);
        drop(replug);
        next_event(&p.events, Event::Connected);
        p.finish();
    }
}
