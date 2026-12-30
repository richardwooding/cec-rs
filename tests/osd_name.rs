//! How a `Device` picks its OSD name: from the transport, then the options,
//! then "Linux".

mod common;

use std::cell::RefCell;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use cec_playback::{
    Device, Error, Message, Opcode, Options, Received, State, Transport, MAX_OSD_NAME_LEN,
};
use common::{frame, FakeTransport, CONNECTED};

/// A transport whose adapter answers `<Give OSD Name>` itself.
struct NamedTransport {
    inner: Arc<FakeTransport>,
    name: Option<&'static str>,
}

impl Transport for NamedTransport {
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error> {
        self.inner.receive(timeout)
    }
    fn transmit(&self, msg: &Message) -> Result<(), Error> {
        self.inner.transmit(msg)
    }
    fn state(&self) -> State {
        self.inner.state()
    }
    fn osd_name(&self) -> Option<&str> {
        self.name
    }
}

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Records warnings per thread, so tests running in parallel don't see
/// each other's.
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
    // Only this test binary sets a logger; ignore "already set".
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}

fn new_device<T: Transport>(t: T, opt: &str) -> Device<T> {
    let (tx, _rx) = mpsc::sync_channel(1);
    Device::new(
        t,
        Options {
            osd_name: opt.into(),
            ..Options::default()
        },
        tx,
    )
}

/// The transport in a resolution test case.
#[derive(Clone, Copy)]
enum T {
    /// A transport that doesn't implement `Transport::osd_name`.
    Plain,
    /// A transport whose `osd_name` returns this.
    Named(Option<&'static str>),
}

#[test]
fn osd_name_resolution() {
    use T::*;
    // (case, transport, option, want, warning logged)
    let cases: &[(&str, T, &str, &str, bool)] = &[
        ("default", Plain, "", "Linux", false),
        ("option only", Plain, "Living room", "Living room", false),
        (
            "transport only",
            Named(Some("Kitchen")),
            "",
            "Kitchen",
            false,
        ),
        (
            "both equal",
            Named(Some("Kitchen")),
            "Kitchen",
            "Kitchen",
            false,
        ),
        (
            "equal after truncation",
            Named(Some("A very long device name")),
            "A very long device",
            "A very long de",
            false,
        ),
        (
            "both differ",
            Named(Some("Kitchen")),
            "Living room",
            "Kitchen",
            true,
        ),
        (
            "transport name None",
            Named(None),
            "Living room",
            "Living room",
            false,
        ),
        (
            "transport name empty",
            Named(Some("")),
            "Living room",
            "Living room",
            false,
        ),
        ("neither", Named(None), "", "Linux", false),
        (
            "transport name truncated",
            Named(Some("Wohnzimmer Feü")),
            "",
            "Wohnzimmer Fe",
            false,
        ),
    ];
    for &(case, transport, opt, want, warn) in cases {
        take_warnings();
        let got = match transport {
            Plain => new_device(FakeTransport::with_state(CONNECTED), opt)
                .osd_name()
                .to_owned(),
            Named(name) => new_device(
                NamedTransport {
                    inner: FakeTransport::with_state(CONNECTED),
                    name,
                },
                opt,
            )
            .osd_name()
            .to_owned(),
        };
        assert_eq!(got, want, "{case}");
        assert!(got.len() <= MAX_OSD_NAME_LEN, "{case}");
        let warnings = take_warnings();
        let warned = warnings
            .iter()
            .any(|w| w.contains("the TV sees the adapter's"));
        assert_eq!(warned, warn, "{case}: warnings {warnings:?}");
    }
}

/// `Arc<T>` forwards the transport's name.
#[test]
fn osd_name_through_arc() {
    take_warnings();
    let t = Arc::new(NamedTransport {
        inner: FakeTransport::with_state(CONNECTED),
        name: Some("Kitchen"),
    });
    assert_eq!(new_device(t, "").osd_name(), "Kitchen");
    assert_eq!(take_warnings(), Vec::<String>::new());
}

/// With a named transport the device's own `<Give OSD Name>` reply (for
/// transports that pass the query on) uses the transport's name too.
#[test]
fn osd_name_from_transport_answers_query() {
    let ft = FakeTransport::with_state(CONNECTED);
    let d = new_device(
        NamedTransport {
            inner: ft.clone(),
            name: Some("Kitchen"),
        },
        "",
    );
    d.handle_state(ft.state());
    ft.take();
    d.handle(&frame(&[0x04, 0x46])); // Give OSD Name
    let sent = ft.take();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].opcode, Some(Opcode::SetOsdName));
    assert_eq!(sent[0].operands, b"Kitchen");
}
