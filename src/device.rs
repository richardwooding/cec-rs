use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::vendor::*;
use crate::{
    AbortReason, Error, Key, LogicalAddr, MenuState, Message, Opcode, PhysAddr, PowerStatus,
};

/// How long [`Device::run`] waits in [`Transport::receive`] before checking
/// its [`StopToken`] again.
pub const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Longest OSD name CEC carries, in bytes.
pub const MAX_OSD_NAME_LEN: usize = 14;

/// The OSD name used when none is given.
pub(crate) const DEFAULT_OSD_NAME: &str = "Linux";

/// The adapter's address state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct State {
    /// Physical address; [`PhysAddr::INVALID`] while no sink is connected.
    pub phys: PhysAddr,
    /// Logical address; [`LogicalAddr::UNREGISTERED`] while not claimed.
    pub logical: LogicalAddr,
}

impl State {
    /// No sink connected and no address claimed.
    pub const DISCONNECTED: State = State {
        phys: PhysAddr::INVALID,
        logical: LogicalAddr::UNREGISTERED,
    };

    /// Whether a sink with a valid physical address is present and we hold a
    /// logical address.
    pub fn is_connected(&self) -> bool {
        self.phys != PhysAddr::INVALID && self.logical != LogicalAddr::UNREGISTERED
    }
}

impl Default for State {
    fn default() -> Self {
        State::DISCONNECTED
    }
}

/// Something a [`Transport`] received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    /// A CEC message from the bus.
    Message(Message),
    /// The adapter's addresses changed.
    State(State),
}

/// A configured CEC adapter: [`Adapter`](crate::Adapter) on Linux, or your
/// own implementation in tests.
///
/// Methods take `&self` so that a [`Device`] can transmit (for example from
/// [`Device::one_touch_play`] on another thread) while [`Device::run`] is
/// waiting in [`receive`](Transport::receive).
///
/// A transport whose adapter answers `<Give OSD Name>` itself, as the
/// kernel does for an [`Adapter`](crate::Adapter), should also implement
/// [`osd_name`](Transport::osd_name), so that the name is given in one
/// place (see [`Options::osd_name`]).
pub trait Transport: Send + Sync {
    /// Waits up to `timeout` for a message or a state change. Returns
    /// `Ok(None)` if nothing arrived in time; it may also return `Ok(None)`
    /// early.
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error>;

    /// Sends a message.
    fn transmit(&self, msg: &Message) -> Result<(), Error>;

    /// Returns the current addresses.
    fn state(&self) -> State;

    /// The OSD name the adapter itself answers `<Give OSD Name>` with, if
    /// it does. [`Device::new`] uses it in preference to
    /// [`Options::osd_name`], since it is the name the TV sees. The default
    /// returns `None`: the [`Device`] answers the query.
    fn osd_name(&self) -> Option<&str> {
        None
    }

    /// Re-claims the logical address with the given vendor ID (an IEEE
    /// OUI such as [`VENDOR_LG`](crate::VENDOR_LG)), which the adapter then
    /// reports in `<Device Vendor ID>`. The address is dropped and claimed
    /// again in the background; the resulting state changes arrive through
    /// [`receive`](Transport::receive), and the [`Device`] doesn't report
    /// them as a disconnect. Setting the vendor ID the adapter already has
    /// should do nothing.
    ///
    /// [`Options::match_tv_vendor`] uses it. The default returns
    /// [`Error::Unsupported`], and the device then logs a warning and
    /// carries on with its own vendor ID. [`Adapter`](crate::Adapter)
    /// implements it.
    fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        let _ = vendor_id;
        Err(Error::Unsupported)
    }
}

impl<T: Transport + ?Sized> Transport for Arc<T> {
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error> {
        (**self).receive(timeout)
    }
    fn transmit(&self, msg: &Message) -> Result<(), Error> {
        (**self).transmit(msg)
    }
    fn state(&self) -> State {
        (**self).state()
    }
    fn osd_name(&self) -> Option<&str> {
        (**self).osd_name()
    }
    fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        (**self).set_vendor_id(vendor_id)
    }
}

/// Produced by a [`Device`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A remote-control key went down (`pressed: true`) or up. Every press
    /// is followed by a release.
    Key {
        /// The key.
        key: Key,
        /// `true` for a press, `false` for a release.
        pressed: bool,
    },
    /// We became the active source.
    ActiveSource,
    /// Another device became the active source.
    InactiveSource,
    /// The TV (or a broadcast) asked us to go to standby.
    Standby,
    /// A sink with a valid physical address is present and we hold a
    /// logical address.
    Connected,
    /// The sink went away or we lost our logical address.
    Disconnected,
}

/// Where a [`Device`] delivers its [`Event`]s.
///
/// `send` is called on whichever thread is driving the device and must not
/// block. Implemented for [`mpsc::SyncSender`] (events are dropped, with a
/// warning, when it is full), [`mpsc::Sender`], [`FnSink`] and, with the
/// `tokio` feature, tokio's `mpsc::Sender` and `mpsc::UnboundedSender`.
pub trait EventSink: Send + Sync + 'static {
    /// Delivers an event. Returns `false` if it was dropped.
    fn send(&self, event: Event) -> bool;
}

impl EventSink for mpsc::SyncSender<Event> {
    fn send(&self, event: Event) -> bool {
        self.try_send(event).is_ok()
    }
}

impl EventSink for mpsc::Sender<Event> {
    fn send(&self, event: Event) -> bool {
        mpsc::Sender::send(self, event).is_ok()
    }
}

#[cfg(feature = "tokio")]
impl EventSink for tokio::sync::mpsc::Sender<Event> {
    fn send(&self, event: Event) -> bool {
        self.try_send(event).is_ok()
    }
}

#[cfg(feature = "tokio")]
impl EventSink for tokio::sync::mpsc::UnboundedSender<Event> {
    fn send(&self, event: Event) -> bool {
        tokio::sync::mpsc::UnboundedSender::send(self, event).is_ok()
    }
}

/// An [`EventSink`] that calls a function.
///
/// ```
/// use cec_playback::{Event, FnSink};
/// let sink = FnSink(|ev: Event| println!("{ev:?}"));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FnSink<F>(pub F);

impl<F: Fn(Event) + Send + Sync + 'static> EventSink for FnSink<F> {
    fn send(&self, event: Event) -> bool {
        (self.0)(event);
        true
    }
}

/// Where [`Device::volume_up`], [`Device::volume_down`] and
/// [`Device::mute`] send their keys ([`Options::volume_target`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VolumeTarget {
    /// The audio system ([`LogicalAddr::AUDIO_SYSTEM`]) if the device has
    /// seen one on the bus ([`Device::audio_system_present`]), otherwise
    /// the TV. The default.
    #[default]
    Auto,
    /// Always the TV ([`LogicalAddr::TV`]).
    Tv,
    /// Always the audio system ([`LogicalAddr::AUDIO_SYSTEM`]).
    AudioSystem,
}

/// Configures a [`Device`].
///
/// The struct is `#[non_exhaustive]`, so that new options are not
/// breaking changes: start from [`Options::default()`] and set fields with
/// the `with_*` methods.
///
/// ```
/// use cec_playback::{Options, VolumeTarget};
///
/// let opts = Options::default()
///     .with_wake_tv(true)
///     .with_volume_target(VolumeTarget::Tv)
///     .with_match_tv_vendor(true);
/// assert!(opts.wake_tv && opts.match_tv_vendor);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// The name the TV shows for this device, for transports that have no
    /// name of their own. At most [`MAX_OSD_NAME_LEN`] bytes; longer names
    /// are cut on a character boundary. CEC expects ASCII, so other
    /// characters may not display. Empty (the default) means unset.
    ///
    /// Leave it empty with an [`Adapter`](crate::Adapter): the kernel
    /// answers the TV's `<Give OSD Name>` with the name passed to
    /// [`Adapter::open`](crate::Adapter::open), and the [`Device`] takes
    /// that name from the transport ([`Transport::osd_name`]). If both are
    /// set and differ, the transport's name wins, since it is the one the
    /// TV sees, and [`Device::new`] logs a warning. With a transport that
    /// has no name of its own, the device answers `<Give OSD Name>` with
    /// this name, or `"Linux"` if it is empty.
    pub osd_name: String,
    /// Power the TV on and switch it to our input when a sink is connected
    /// (One Touch Play).
    pub wake_tv: bool,
    /// Where the volume methods send their keys. The default,
    /// [`VolumeTarget::Auto`], picks the audio system when one has been
    /// seen and the TV otherwise.
    pub volume_target: VolumeTarget,
    /// Claim the TV's vendor ID once the TV reports it, for an LG,
    /// Panasonic, Toshiba or Philips TV. Some of these only start their
    /// vendor handshakes (LG SimpLink, Panasonic's extra remote buttons)
    /// with a device of their own brand; libcec imitates them the same
    /// way. The transport must implement [`Transport::set_vendor_id`], as
    /// [`Adapter`](crate::Adapter) does: it drops and re-claims the
    /// logical address, which the device does not report as a disconnect.
    /// Off by default. See "TV brands" in the README.
    pub match_tv_vendor: bool,
}

impl Options {
    /// Sets [`osd_name`](Self::osd_name).
    #[must_use]
    pub fn with_osd_name(mut self, osd_name: impl Into<String>) -> Self {
        self.osd_name = osd_name.into();
        self
    }

    /// Sets [`wake_tv`](Self::wake_tv).
    #[must_use]
    pub fn with_wake_tv(mut self, wake_tv: bool) -> Self {
        self.wake_tv = wake_tv;
        self
    }

    /// Sets [`volume_target`](Self::volume_target).
    #[must_use]
    pub fn with_volume_target(mut self, volume_target: VolumeTarget) -> Self {
        self.volume_target = volume_target;
        self
    }

    /// Sets [`match_tv_vendor`](Self::match_tv_vendor).
    #[must_use]
    pub fn with_match_tv_vendor(mut self, match_tv_vendor: bool) -> Self {
        self.match_tv_vendor = match_tv_vendor;
        self
    }
}

/// Cuts `name` to at most [`MAX_OSD_NAME_LEN`] bytes on a character boundary.
pub(crate) fn truncate_osd_name(name: &str) -> &str {
    if name.len() <= MAX_OSD_NAME_LEN {
        return name;
    }
    let mut end = MAX_OSD_NAME_LEN;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Picks a [`Device`]'s OSD name: the transport's if it has one (that is
/// what the TV sees), else the option, else [`DEFAULT_OSD_NAME`].
fn resolve_osd_name(own: Option<&str>, opt: &str) -> String {
    let own = truncate_osd_name(own.unwrap_or(""));
    let opt = truncate_osd_name(opt);
    let name = match (own, opt) {
        ("", "") => DEFAULT_OSD_NAME,
        ("", opt) => opt,
        (own, "") => own,
        (own, opt) => {
            if own != opt {
                log::warn!(
                    "cec: Options::osd_name {opt:?} differs from the adapter's OSD name {own:?}; \
                     the TV sees the adapter's"
                );
            }
            own
        }
    };
    name.to_owned()
}

/// Stops [`Device::run`]. Clones share the same flag.
#[derive(Clone, Debug, Default)]
pub struct StopToken(Arc<AtomicBool>);

impl StopToken {
    /// A token that has not been stopped.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks every `run` using this token to return. It returns within
    /// about [`POLL_INTERVAL`].
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether [`stop`](Self::stop) has been called.
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Inner {
    state: State,
    active: bool,
    last_key: Option<Key>,
    key_held: bool,
    connected: bool,
    audio_system: bool,
    /// The TV's vendor ID: set from a `<Device Vendor ID>` from logical
    /// address 0, cleared on disconnect.
    tv_vendor: Option<u32>,
    /// The vendor ID last claimed through `Transport::set_vendor_id`.
    own_vendor: Option<u32>,
    /// Set while that claim is under way (see `Options::match_tv_vendor`).
    reclaiming: bool,
}

/// The playback-device side of the CEC protocol.
///
/// A `Device` is `Sync`: put it in an [`Arc`] to call
/// [`one_touch_play`](Self::one_touch_play) or
/// [`standby_tv`](Self::standby_tv) while another thread is in
/// [`run`](Self::run).
///
/// ```no_run
/// use std::sync::{mpsc, Arc};
/// use cec_playback::{Adapter, Device, Event, Options, StopToken};
///
/// let adapter = Adapter::open("/dev/cec0", "Living room")?;
/// let (tx, rx) = mpsc::sync_channel(32);
/// let opts = Options::default().with_wake_tv(true);
/// let device = Arc::new(Device::new(adapter, opts, tx));
/// let stop = StopToken::new();
/// let runner = {
///     let (device, stop) = (device.clone(), stop.clone());
///     std::thread::spawn(move || device.run(&stop))
/// };
/// for ev in rx {
///     if let Event::Key { key, pressed: true } = ev {
///         println!("pressed {key}");
///     }
/// }
/// # stop.stop();
/// # runner.join().unwrap()?;
/// # Ok::<(), cec_playback::Error>(())
/// ```
pub struct Device<T> {
    pub(crate) transport: T,
    osd_name: String,
    wake_tv: bool,
    volume_target: VolumeTarget,
    match_tv_vendor: bool,
    sink: Box<dyn EventSink>,
    inner: Mutex<Inner>,
}

impl<T: std::fmt::Debug> std::fmt::Debug for Device<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("transport", &self.transport)
            .field("osd_name", &self.osd_name)
            .field("wake_tv", &self.wake_tv)
            .field("volume_target", &self.volume_target)
            .field("match_tv_vendor", &self.match_tv_vendor)
            .finish_non_exhaustive()
    }
}

impl<T: Transport> Device<T> {
    /// Wraps a transport. Events go to `sink`.
    ///
    /// The OSD name is the transport's ([`Transport::osd_name`]) if it has
    /// one, else [`Options::osd_name`], else `"Linux"`. If the transport's
    /// name and the option are both set and differ, the transport's wins
    /// and a warning is logged.
    pub fn new(transport: T, options: Options, sink: impl EventSink) -> Self {
        let osd_name = resolve_osd_name(transport.osd_name(), &options.osd_name);
        Device {
            transport,
            osd_name,
            wake_tv: options.wake_tv,
            volume_target: options.volume_target,
            match_tv_vendor: options.match_tv_vendor,
            sink: Box::new(sink),
            inner: Mutex::new(Inner::default()),
        }
    }

    /// The transport.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// The current physical and logical address: the transport's
    /// [`state`](Transport::state).
    pub fn state(&self) -> State {
        self.transport.state()
    }

    /// The name the TV shows for this device: the one it answers
    /// `<Give OSD Name>` with, and with an [`Adapter`](crate::Adapter) the
    /// one the kernel answers with.
    pub fn osd_name(&self) -> &str {
        &self.osd_name
    }

    /// Processes messages until `stop` is stopped (returns `Ok`) or the
    /// transport fails (returns the error).
    pub fn run(&self, stop: &StopToken) -> Result<(), Error> {
        self.handle_state(self.transport.state());
        while !stop.is_stopped() {
            match self.transport.receive(POLL_INTERVAL) {
                Ok(Some(r)) => self.dispatch(r),
                Ok(None) => {}
                Err(_) if stop.is_stopped() => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub(crate) fn dispatch(&self, r: Received) {
        match r {
            Received::Message(m) => self.handle(&m),
            Received::State(s) => self.handle_state(s),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: Event) {
        if !self.sink.send(event) {
            log::warn!("cec: event dropped: {event:?}");
        }
    }

    fn send(&self, msg: Message) {
        if let Err(e) = self.transport.transmit(&msg) {
            log::debug!("cec: transmit failed: {msg}: {e}");
        }
    }

    /// Processes an adapter state change: emits [`Event::Connected`] or
    /// [`Event::Disconnected`] on transitions, and wakes the TV on connect
    /// if [`Options::wake_tv`] is set. On connect it also asks the audio
    /// system for its status (`<Give System Audio Mode Status>` to logical
    /// address 5), so that a reply marks it present; losing the physical
    /// address forgets it (see [`audio_system_present`](Self::audio_system_present)).
    /// It then asks the TV for its vendor ID (`<Give Device Vendor ID>` to
    /// address 0; see [`tv_vendor_id`](Self::tv_vendor_id)), which a
    /// disconnect forgets.
    ///
    /// While [`Options::match_tv_vendor`] is re-claiming the logical
    /// address, state changes that keep the physical address are not
    /// reported: no disconnect, no connect, no second One Touch Play.
    ///
    /// Called by [`run`](Self::run); public for custom event loops and
    /// tests.
    pub fn handle_state(&self, s: State) {
        let (was, now) = {
            let mut inner = self.lock();
            inner.state = s;
            let now = s.is_connected();
            if inner.reclaiming && s.phys != PhysAddr::INVALID {
                // set_vendor_id is re-claiming the logical address: the
                // link is still up, so report nothing and keep what is
                // known about the bus. The re-claim is over once an
                // address is claimed again.
                inner.reclaiming = !now;
                drop(inner);
                log::info!(
                    "cec: adapter state: phys {} logical {} (reclaiming: {})",
                    s.phys,
                    s.logical,
                    !now
                );
                return;
            }
            inner.reclaiming = false;
            let was = inner.connected;
            inner.connected = now;
            if s.phys == PhysAddr::INVALID {
                inner.audio_system = false;
            }
            if !now {
                inner.tv_vendor = None;
            }
            (was, now)
        };
        log::info!("cec: adapter state: phys {} logical {}", s.phys, s.logical);
        if now && !was {
            self.emit(Event::Connected);
            if self.wake_tv {
                self.one_touch_play();
            }
            self.send(Message::new(
                s.logical,
                LogicalAddr::AUDIO_SYSTEM,
                Opcode::GiveSystemAudioModeStatus,
                &[],
            ));
            // Ask the TV for its vendor ID, for the TV-brand quirks. Its
            // <Device Vendor ID> reply is handled in `handle`.
            self.send(Message::new(
                s.logical,
                LogicalAddr::TV,
                Opcode::GiveDeviceVendorId,
                &[],
            ));
        } else if !now && was {
            self.emit(Event::Disconnected);
        }
    }

    /// One Touch Play: wakes the TV and makes this device the active source
    /// (the TV switches to its input).
    pub fn one_touch_play(&self) {
        let s = {
            let mut inner = self.lock();
            inner.active = true;
            inner.state
        };
        self.send(Message::new(
            s.logical,
            LogicalAddr::TV,
            Opcode::ImageViewOn,
            &[],
        ));
        self.send(Message::new(
            s.logical,
            LogicalAddr::BROADCAST,
            Opcode::ActiveSource,
            &s.phys.to_operands(),
        ));
        self.emit(Event::ActiveSource);
    }

    /// Asks the TV to go to standby.
    pub fn standby_tv(&self) {
        let s = self.lock().state;
        self.send(Message::new(
            s.logical,
            LogicalAddr::TV,
            Opcode::Standby,
            &[],
        ));
    }

    /// Whether this device is the active source.
    pub fn is_active(&self) -> bool {
        self.lock().active
    }

    /// Presses and releases Volume Up on the [volume target](VolumeTarget).
    ///
    /// Sends `<User Control Pressed>` with [`Key::VolumeUp`], then
    /// `<User Control Released>`. Like [`standby_tv`](Self::standby_tv),
    /// it doesn't wait for or report the result: a failed transmission is
    /// logged at `debug`.
    pub fn volume_up(&self) {
        self.press_volume_key(Key::VolumeUp);
    }

    /// Presses and releases Volume Down on the [volume target](VolumeTarget).
    /// See [`volume_up`](Self::volume_up).
    pub fn volume_down(&self) {
        self.press_volume_key(Key::VolumeDown);
    }

    /// Presses and releases Mute on the [volume target](VolumeTarget). Mute
    /// is a toggle, as on a remote: it mutes or unmutes. See
    /// [`volume_up`](Self::volume_up).
    pub fn mute(&self) {
        self.press_volume_key(Key::Mute);
    }

    /// Whether the device has seen an audio system (logical address 5) on
    /// the bus: any message from address 5, such as its reply to the
    /// `<Give System Audio Mode Status>` the device sends on connect, or
    /// a broadcast like `<Report Physical Address>` or
    /// `<Set System Audio Mode>`. Cleared when the physical address is
    /// lost (the HDMI link goes away). With [`VolumeTarget::Auto`] this
    /// decides where the volume keys go.
    pub fn audio_system_present(&self) -> bool {
        self.lock().audio_system
    }

    fn press_volume_key(&self, key: Key) {
        let (s, audio_system) = {
            let inner = self.lock();
            (inner.state, inner.audio_system)
        };
        let to = match self.volume_target {
            VolumeTarget::Tv => LogicalAddr::TV,
            VolumeTarget::AudioSystem => LogicalAddr::AUDIO_SYSTEM,
            VolumeTarget::Auto if audio_system => LogicalAddr::AUDIO_SYSTEM,
            VolumeTarget::Auto => LogicalAddr::TV,
        };
        self.send(Message::new(
            s.logical,
            to,
            Opcode::UserControlPressed,
            &[key.code()],
        ));
        self.send(Message::new(
            s.logical,
            to,
            Opcode::UserControlReleased,
            &[],
        ));
    }

    /// Processes one received message. Called by [`run`](Self::run);
    /// public for custom event loops and tests.
    pub fn handle(&self, m: &Message) {
        if m.initiator == LogicalAddr::AUDIO_SYSTEM {
            self.lock().audio_system = true;
        }
        let Some(op) = m.opcode else { return };
        // Normalise a hand-built `Opcode::Other(0x82)` to its named variant.
        let op = Opcode::from_code(op.code());
        let s = self.lock().state;
        let me = s.logical;
        let ops = m.operands.as_slice();

        match op {
            // Samsung TVs (Anynet+) send some remote buttons, Return among
            // them, as <Vendor Remote Button Down/Up> with a key code in
            // place of <User Control Pressed/Released>; libcec reads them
            // the same way.
            Opcode::UserControlPressed | Opcode::VendorRemoteButtonDown => {
                let Some(&code) = ops.first() else { return };
                self.key_down(Key::from_code(code));
            }

            Opcode::UserControlReleased | Opcode::VendorRemoteButtonUp => self.key_up(),

            Opcode::VendorCommandWithId => self.vendor_command_with_id(m, s),

            Opcode::VendorCommand => self.vendor_command(m, s),

            Opcode::DeviceVendorId => {
                if let Some(v) = vendor_from(ops) {
                    if m.initiator == LogicalAddr::TV {
                        self.on_tv_vendor(v);
                    }
                }
            }

            Opcode::GiveOsdName => {
                self.send(Message::new(
                    me,
                    m.initiator,
                    Opcode::SetOsdName,
                    self.osd_name.as_bytes(),
                ));
            }

            Opcode::GiveDevicePowerStatus => {
                self.send(Message::new(
                    me,
                    m.initiator,
                    Opcode::ReportPowerStatus,
                    &[PowerStatus::On as u8],
                ));
            }

            Opcode::MenuRequest => {
                // Many TVs only forward remote keys while the menu is
                // "activated".
                self.send(Message::new(
                    me,
                    m.initiator,
                    Opcode::MenuStatus,
                    &[MenuState::Activated as u8],
                ));
            }

            Opcode::RequestActiveSource => {
                if self.is_active() {
                    self.announce_active_source(s);
                }
            }

            Opcode::SetStreamPath => {
                if PhysAddr::from_operands(ops) == Some(s.phys) {
                    self.set_active(true);
                    self.announce_active_source(s);
                }
            }

            Opcode::RoutingChange => {
                if ops.len() >= 4 {
                    if let Some(p) = PhysAddr::from_operands(&ops[2..]) {
                        self.set_active(p == s.phys);
                    }
                }
            }

            Opcode::RoutingInformation => {
                if let Some(p) = PhysAddr::from_operands(ops) {
                    self.set_active(p == s.phys);
                }
            }

            Opcode::ActiveSource => {
                if let Some(p) = PhysAddr::from_operands(ops) {
                    if p != s.phys {
                        self.set_active(false);
                    }
                }
            }

            Opcode::Standby => {
                self.set_active(false);
                self.emit(Event::Standby);
            }

            // Informational, or answered by the kernel CEC core.
            Opcode::FeatureAbort
            | Opcode::Abort
            | Opcode::ReportPowerStatus
            | Opcode::ReportPhysicalAddr
            | Opcode::CecVersion
            | Opcode::SetOsdName
            | Opcode::MenuStatus
            | Opcode::InactiveSource
            | Opcode::ImageViewOn
            | Opcode::TextViewOn
            | Opcode::ReportFeatures
            | Opcode::GivePhysicalAddr
            | Opcode::GiveDeviceVendorId
            | Opcode::GetCecVersion
            | Opcode::GiveFeatures
            | Opcode::SystemAudioModeStatus => {}

            // A playback device takes no part in System Audio Control, so
            // these are aborted, as they were before they had names.
            Opcode::SetSystemAudioMode | Opcode::GiveSystemAudioModeStatus | Opcode::Other(_) => {
                if !m.is_broadcast() && m.destination == me {
                    self.send(Message::new(
                        me,
                        m.initiator,
                        Opcode::FeatureAbort,
                        &[op.code(), AbortReason::Unrecognized as u8],
                    ));
                }
            }
        }
    }

    /// Reports a key press: from `<User Control Pressed>`, a Samsung
    /// `<Vendor Remote Button Down>` or a Toshiba vendor command.
    fn key_down(&self, key: Key) {
        let (prev, repeat) = {
            let mut inner = self.lock();
            let prev = if inner.key_held { inner.last_key } else { None };
            // A Philips TV repeats <User Control Pressed> with no release
            // while a key is held, and some keys (Info) keep repeating
            // after one press. Like libcec's PHCommandHandler, release and
            // press again for the keys that may be held, and drop the
            // repeat of any other.
            let repeat = prev == Some(key) && inner.tv_vendor == Some(VENDOR_PHILIPS);
            if repeat && !philips_repeatable(key) {
                return;
            }
            inner.last_key = Some(key);
            inner.key_held = true;
            (prev, repeat)
        };
        if let Some(prev) = prev {
            if prev != key || repeat {
                // A different key (or a Philips repeat) without a release
                // in between: release the old one.
                self.emit(Event::Key {
                    key: prev,
                    pressed: false,
                });
            }
        }
        self.emit(Event::Key { key, pressed: true });
    }

    /// Reports the release of the key held, if any.
    fn key_up(&self) {
        let (key, held) = {
            let mut inner = self.lock();
            let r = (inner.last_key, inner.key_held);
            inner.key_held = false;
            r
        };
        if let (Some(key), true) = (key, held) {
            self.emit(Event::Key {
                key,
                pressed: false,
            });
        }
    }

    /// The TV's vendor ID (an IEEE OUI: [`VENDOR_LG`](crate::VENDOR_LG),
    /// [`VENDOR_SAMSUNG`](crate::VENDOR_SAMSUNG) and the other `VENDOR_`
    /// constants, or another vendor's), once the TV has reported it with
    /// `<Device Vendor ID>`; `None` until then. The device asks for it
    /// each time it connects and forgets it on disconnect. It decides
    /// which TV-brand quirks apply (see "TV brands" in the README).
    pub fn tv_vendor_id(&self) -> Option<u32> {
        self.lock().tv_vendor
    }

    /// Records the TV's vendor ID and, with [`Options::match_tv_vendor`],
    /// re-claims the logical address with it.
    fn on_tv_vendor(&self, v: u32) {
        let do_match = {
            let mut inner = self.lock();
            inner.tv_vendor = Some(v);
            self.match_tv_vendor && imitated_vendor(v) && inner.own_vendor != Some(v)
        };
        log::info!("cec: TV vendor: {}", vendor_name(v));
        if !do_match {
            return;
        }
        // The re-claim drops the logical address and claims it again; the
        // state changes it causes are not reported as a disconnect.
        self.lock().reclaiming = true;
        match self.transport.set_vendor_id(v) {
            Ok(()) => {
                self.lock().own_vendor = Some(v);
                log::info!("cec: claimed the TV's vendor ID: {}", vendor_name(v));
            }
            Err(e) => {
                self.lock().reclaiming = false;
                if matches!(e, Error::Unsupported) {
                    log::warn!(
                        "cec: Options::match_tv_vendor is set but the transport can't set \
                         its vendor ID (Transport::set_vendor_id)"
                    );
                } else {
                    log::warn!(
                        "cec: could not claim the TV's vendor ID ({}): {e}",
                        vendor_name(v)
                    );
                }
            }
        }
    }

    /// Handles `<Vendor Command With ID>`.
    fn vendor_command_with_id(&self, m: &Message, s: State) {
        let Some(v) = vendor_from(&m.operands) else {
            return;
        };
        if m.operands.len() < 4 {
            return;
        }
        let ops = &m.operands[3..];
        match v {
            // The message names its vendor, so this needs no TV-vendor check.
            VENDOR_TOSHIBA => match ops {
                [TOSHIBA_KEY_PRESSED, TOSHIBA_TOP_MENU] => self.key_down(Key::TOP_MENU),
                [TOSHIBA_KEY_PRESSED, TOSHIBA_DVD_MENU] => self.key_down(Key::DVD_MENU),
                [TOSHIBA_KEY_RELEASED, ..] => self.key_up(),
                _ => {}
            },
            VENDOR_PANASONIC => {
                // The TV broadcasts 20 00 once it has powered up; libcec
                // answers with the capabilities and a fresh <Active
                // Source> if it is the active source, so the TV switches
                // to it.
                if m.initiator == LogicalAddr::TV
                    && m.is_broadcast()
                    && self.tv_vendor_id() == Some(VENDOR_PANASONIC)
                    && ops.len() >= 2
                    && ops[0] == PANASONIC_POWER_CHANGE
                    && ops[1] == PANASONIC_POWERED_UP
                {
                    self.send(Message::new(
                        s.logical,
                        LogicalAddr::TV,
                        Opcode::VendorCommand,
                        &PANASONIC_CAPABILITIES,
                    ));
                    self.reannounce_if_active(s);
                }
            }
            _ => {}
        }
    }

    /// Handles `<Vendor Command>`, which carries no vendor ID: it is read
    /// by the TV's vendor.
    fn vendor_command(&self, m: &Message, s: State) {
        if m.initiator != LogicalAddr::TV {
            return;
        }
        let ops = m.operands.as_slice();
        let Some(v) = self.tv_vendor_id() else { return };
        if ops.is_empty() {
            return;
        }
        let me = s.logical;
        let direct = m.destination == me;
        match v {
            VENDOR_LG => match ops {
                // The TV starts SimpLink when it powers on.
                [LG_INIT] if direct => self.send(Message::new(
                    me,
                    LogicalAddr::TV,
                    Opcode::VendorCommand,
                    &[LG_ACK_INIT, LG_TYPE_HDD_RECORDER],
                )),
                [LG_CONNECT_REQUEST, _] if direct => self.send(Message::new(
                    me,
                    LogicalAddr::TV,
                    Opcode::VendorCommand,
                    &[LG_SET_DEVICE_MODE, LG_DEVICE_TYPE_RECORDER],
                )),
                [LG_POWER_ON, _] => {
                    // The TV powers on the source it wants to show: become
                    // it. libcec waits 3 s for the TV to switch inputs
                    // first; this answers at once.
                    self.set_active(true);
                    self.announce_active_source(s);
                }
                [LG_REQUEST_RECONNECT | LG_REQUEST_POWER_STATUS] if direct => {
                    self.send(Message::new(
                        me,
                        LogicalAddr::TV,
                        Opcode::ReportPowerStatus,
                        &[PowerStatus::On as u8],
                    ))
                }
                _ => {}
            },
            // The TV asks for the capabilities with 10 01 <x>.
            VENDOR_PANASONIC => match ops {
                [0x10, 0x01, _] if direct => {
                    self.send(Message::new(
                        me,
                        LogicalAddr::TV,
                        Opcode::VendorCommand,
                        &PANASONIC_CAPABILITIES,
                    ));
                    self.reannounce_if_active(s);
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Broadcasts `<Active Source>` if this device is it.
    fn reannounce_if_active(&self, s: State) {
        if self.is_active() {
            self.announce_active_source(s);
        }
    }

    fn announce_active_source(&self, s: State) {
        self.send(Message::new(
            s.logical,
            LogicalAddr::BROADCAST,
            Opcode::ActiveSource,
            &s.phys.to_operands(),
        ));
    }

    fn set_active(&self, active: bool) {
        let changed = {
            let mut inner = self.lock();
            let changed = inner.active != active;
            inner.active = active;
            changed
        };
        if changed {
            self.emit(if active {
                Event::ActiveSource
            } else {
                Event::InactiveSource
            });
        }
    }
}
