use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::device::{truncate_osd_name, DEFAULT_OSD_NAME};
use crate::sys::*;
use crate::{Error, LogicalAddr, Message, PhysAddr, Received, State, Transport};

/// Issues an ioctl whose argument is a pointer to `T`.
///
/// # Safety
/// `req` must be an ioctl that reads and/or writes exactly one `T`.
unsafe fn ioctl<T>(fd: RawFd, req: u32, arg: *mut T) -> io::Result<()> {
    // The request parameter is c_ulong on glibc and c_int on musl.
    if libc::ioctl(fd, req as _, arg) < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Reads a CEC device's physical address without opening it as an
/// [`Adapter`]: nothing is claimed, nothing is sent on the bus and the
/// device's mode is left alone. See the crate-level
/// [`read_phys_addr`](crate::read_phys_addr) for the details.
pub fn read_phys_addr(path: impl AsRef<Path>) -> Result<PhysAddr, Error> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| Error::io("open", e))?;
    let mut phys: u16 = 0;
    // SAFETY: CEC_ADAP_G_PHYS_ADDR writes a __u16. The file is closed when
    // it is dropped, on both paths.
    unsafe { ioctl(file.as_raw_fd(), CEC_ADAP_G_PHYS_ADDR, &mut phys) }
        .map_err(|e| Error::io("read physical address", e))?;
    Ok(PhysAddr(phys))
}

/// A Linux CEC adapter (`/dev/cecN`) configured as a playback device.
///
/// The file descriptor is closed on drop.
#[derive(Debug)]
pub struct Adapter {
    file: File,
    osd_name: String,
    /// The vendor ID claimed with; held while re-claiming.
    vendor_id: Mutex<u32>,
}

impl Adapter {
    /// Opens a CEC device node (e.g. `/dev/cec0`) and claims a playback
    /// logical address with the given OSD name, the name the TV shows for
    /// this device: at most [`MAX_OSD_NAME_LEN`](crate::MAX_OSD_NAME_LEN)
    /// bytes (longer names are cut on a character boundary); an empty name
    /// becomes `"Linux"`. The kernel answers the TV's `<Give OSD Name>`
    /// with it, so a [`Device`](crate::Device) on this adapter uses it too
    /// (see [`Adapter::osd_name`]); there is no need to set
    /// [`Options::osd_name`](crate::Options::osd_name).
    ///
    /// The kernel claims the address in the background; the result arrives
    /// as a state change ([`Received::State`]).
    pub fn open(path: impl AsRef<Path>, osd_name: &str) -> Result<Self, Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| Error::io("open", e))?;
        let mut a = Adapter {
            file,
            osd_name: String::new(),
            vendor_id: Mutex::new(CEC_VENDOR_ID_NONE),
        };
        let mut mode = CEC_MODE_INITIATOR | CEC_MODE_FOLLOWER;
        // SAFETY: CEC_S_MODE takes a __u32.
        unsafe { ioctl(a.fd(), CEC_S_MODE, &mut mode) }.map_err(|e| Error::io("set mode", e))?;
        a.osd_name = a.claim(osd_name, CEC_VENDOR_ID_NONE)?;
        Ok(a)
    }

    /// Re-claims the adapter's logical address with the given vendor ID
    /// (an IEEE OUI such as [`VENDOR_LG`](crate::VENDOR_LG)), which the
    /// kernel then broadcasts with `<Device Vendor ID>` and answers `<Give
    /// Device Vendor ID>` with. It clears the logical addresses and claims
    /// again with the same OSD name; the kernel claims in the background,
    /// and state changes ([`Received::State`]) report the result. vivid,
    /// at least, may hand out the next playback address (8 instead of 4).
    /// Setting the vendor ID the adapter already has does nothing.
    ///
    /// A [`Device`](crate::Device) calls this (as
    /// [`Transport::set_vendor_id`]) for
    /// [`Options::match_tv_vendor`](crate::Options::match_tv_vendor).
    ///
    /// # Errors
    ///
    /// [`Error::Io`] if an ioctl fails. The kernel refuses a new
    /// configuration with `EBUSY` while it is still claiming the last one
    /// (e.g. just after the cable is plugged in); that is retried for up
    /// to a second.
    pub fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        let mut cur = self
            .vendor_id
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *cur == vendor_id {
            return Ok(());
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.claim(&self.osd_name, vendor_id) {
                Ok(_) => {
                    *cur = vendor_id;
                    return Ok(());
                }
                Err(Error::Io { source, .. })
                    if source.raw_os_error() == Some(libc::EBUSY) && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The OSD name the adapter claimed (after cutting and defaulting),
    /// which the kernel answers the TV's `<Give OSD Name>` with.
    pub fn osd_name(&self) -> &str {
        &self.osd_name
    }

    fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    fn get_log_addrs(&self) -> io::Result<CecLogAddrs> {
        let mut la = CecLogAddrs::default();
        // SAFETY: CEC_ADAP_G_LOG_ADDRS writes a struct cec_log_addrs.
        unsafe { ioctl(self.fd(), CEC_ADAP_G_LOG_ADDRS, &mut la) }?;
        Ok(la)
    }

    fn set_log_addrs(&self, la: &mut CecLogAddrs) -> io::Result<()> {
        // SAFETY: CEC_ADAP_S_LOG_ADDRS reads and writes a struct cec_log_addrs.
        unsafe { ioctl(self.fd(), CEC_ADAP_S_LOG_ADDRS, la) }
    }

    /// Clears the logical addresses and asks the kernel for one playback
    /// address with `osd_name` and `vendor_id`. Returns the OSD name used
    /// (cut and defaulted).
    fn claim(&self, osd_name: &str, vendor_id: u32) -> Result<String, Error> {
        let cur = self
            .get_log_addrs()
            .map_err(|e| Error::io("get log addrs", e))?;
        if cur.num_log_addrs > 0 {
            self.set_log_addrs(&mut CecLogAddrs::default())
                .map_err(|e| Error::io("clear log addrs", e))?;
        }
        let mut la = CecLogAddrs {
            log_addr: [CEC_LOG_ADDR_INVALID; 4],
            cec_version: CEC_OP_CEC_VERSION_1_4,
            num_log_addrs: 1,
            vendor_id,
            flags: CEC_LOG_ADDRS_FL_ALLOW_UNREG_FALLBACK,
            ..CecLogAddrs::default()
        };
        let name = match truncate_osd_name(osd_name) {
            // With no name the kernel feature-aborts <Give OSD Name>.
            "" => DEFAULT_OSD_NAME,
            name => name,
        };
        la.osd_name[..name.len()].copy_from_slice(name.as_bytes());
        la.primary_device_type[0] = CEC_OP_PRIM_DEVTYPE_PLAYBACK;
        la.log_addr_type[0] = CEC_LOG_ADDR_TYPE_PLAYBACK;
        la.all_device_types[0] = CEC_OP_ALL_DEVTYPE_PLAYBACK;
        // Non-blocking fd: the kernel claims the address in the background
        // and reports it with a state-change event.
        self.set_log_addrs(&mut la)
            .map_err(|e| Error::io("set log addrs", e))?;
        Ok(name.to_owned())
    }

    /// Handles one round of poll results. `Ok(None)` means nothing usable
    /// was read (the caller polls again).
    fn read_ready(&self, revents: libc::c_short) -> Result<Option<Received>, Error> {
        if revents & libc::POLLPRI != 0 {
            let mut ev = CecEvent::default();
            // SAFETY: CEC_DQEVENT reads and writes a struct cec_event.
            match unsafe { ioctl(self.fd(), CEC_DQEVENT, &mut ev) } {
                Ok(()) if ev.event == CEC_EVENT_STATE_CHANGE => {
                    let mut st = self.state();
                    st.phys = PhysAddr(ev.state_change().phys_addr);
                    return Ok(Some(Received::State(st)));
                }
                Ok(()) if ev.event == CEC_EVENT_LOST_MSGS => {
                    log::debug!("cec: kernel dropped received messages");
                }
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(Error::io("dequeue event", e)),
            }
        }
        if revents & libc::POLLIN != 0 {
            let mut cm = CecMsg::default();
            // SAFETY: CEC_RECEIVE reads and writes a struct cec_msg.
            match unsafe { ioctl(self.fd(), CEC_RECEIVE, &mut cm) } {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) => return Err(Error::io("receive", e)),
            }
            if cm.is_transmit_result() {
                // The outcome of one of our transmits, not a message from
                // the bus: without this, standby_tv() would see its own
                // <Standby> and report Event::Standby.
                if cm.tx_status & CEC_TX_STATUS_OK == 0 {
                    let len = (cm.len as usize).min(cm.msg.len());
                    log::debug!(
                        "cec: transmit failed: {:02x?}: tx_status {:#04x}",
                        &cm.msg[..len],
                        cm.tx_status
                    );
                }
                return Ok(None);
            }
            let len = cm.len as usize;
            if len == 0 || len > cm.msg.len() {
                return Ok(None);
            }
            return Ok(Message::decode(&cm.msg[..len]).ok().map(Received::Message));
        }
        if revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(Error::Device);
        }
        Ok(None)
    }
}

impl Transport for Adapter {
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error> {
        let deadline = Instant::now().checked_add(timeout);
        loop {
            let remaining = match deadline {
                Some(d) => d.saturating_duration_since(Instant::now()),
                None => Duration::MAX,
            };
            // Round up so a sub-millisecond remainder doesn't spin.
            let ms = remaining
                .as_micros()
                .div_ceil(1000)
                .min(libc::c_int::MAX as u128) as libc::c_int;
            let mut pfd = libc::pollfd {
                fd: self.fd(),
                events: libc::POLLIN | libc::POLLPRI,
                revents: 0,
            };
            // SAFETY: one valid pollfd.
            let n = unsafe { libc::poll(&mut pfd, 1, ms) };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    if remaining.is_zero() {
                        return Ok(None);
                    }
                    continue;
                }
                return Err(Error::io("poll", e));
            }
            if n == 0 {
                return Ok(None);
            }
            if let Some(r) = self.read_ready(pfd.revents)? {
                return Ok(Some(r));
            }
        }
    }

    /// Queues a message. Does not wait for the bus acknowledgment.
    fn transmit(&self, msg: &Message) -> Result<(), Error> {
        let mut cm = CecMsg::default();
        cm.len = msg.encode_into(&mut cm.msg)? as u32;
        // SAFETY: CEC_TRANSMIT reads and writes a struct cec_msg.
        unsafe { ioctl(self.fd(), CEC_TRANSMIT, &mut cm) }.map_err(|e| Error::io("transmit", e))
    }

    fn state(&self) -> State {
        let mut s = State::DISCONNECTED;
        let mut phys: u16 = 0;
        // SAFETY: CEC_ADAP_G_PHYS_ADDR writes a __u16.
        if unsafe { ioctl(self.fd(), CEC_ADAP_G_PHYS_ADDR, &mut phys) }.is_ok() {
            s.phys = PhysAddr(phys);
        }
        if let Ok(la) = self.get_log_addrs() {
            if la.num_log_addrs > 0 && la.log_addr[0] != CEC_LOG_ADDR_INVALID {
                if let Some(l) = LogicalAddr::new(la.log_addr[0]) {
                    s.logical = l;
                }
            }
        }
        s
    }

    fn osd_name(&self) -> Option<&str> {
        Some(&self.osd_name)
    }

    fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        Adapter::set_vendor_id(self, vendor_id)
    }
}

impl AsFd for Adapter {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}

impl AsRawFd for Adapter {
    fn as_raw_fd(&self) -> RawFd {
        self.fd()
    }
}

#[cfg(feature = "tokio")]
impl crate::Device<Adapter> {
    /// Processes messages on a tokio runtime. Only returns on error (e.g.
    /// the adapter went away); to stop it, drop the future (for example
    /// with `tokio::select!` or by aborting its task).
    ///
    /// Waits for the device with [`tokio::io::unix::AsyncFd`]; message
    /// handling itself never blocks (the adapter is non-blocking). Must be
    /// polled inside a tokio runtime with I/O enabled.
    ///
    /// ```no_run
    /// # async fn example() -> Result<(), cec_playback::Error> {
    /// use cec_playback::{Adapter, Device, Event, Options};
    /// let (tx, mut rx) = tokio::sync::mpsc::channel::<Event>(32);
    /// tokio::spawn(async move {
    ///     while let Some(ev) = rx.recv().await {
    ///         println!("{ev:?}");
    ///     }
    /// });
    /// let adapter = Adapter::open("/dev/cec0", "Living room")?;
    /// Device::new(adapter, Options::default(), tx).run_async().await
    /// # }
    /// ```
    pub async fn run_async(&self) -> Result<(), Error> {
        use tokio::io::{unix::AsyncFd, Interest};

        let interest = Interest::READABLE | Interest::PRIORITY;
        // SAFETY: the fd is owned by `self.transport`, which outlives `afd`
        // (dropped when this future completes or is dropped).
        let afd = unsafe { AsyncFd::register_with_interest(self.transport.as_fd(), interest) }
            .map_err(|e| Error::io("register with tokio", e.into()))?;
        self.handle_state(self.transport.state());
        loop {
            let mut guard = afd
                .ready(interest)
                .await
                .map_err(|e| Error::io("wait for device", e))?;
            // Readiness is edge-triggered: drain everything that is ready
            // (a zero-timeout receive returns None only when poll() reports
            // nothing) before clearing it.
            while let Some(r) = self.transport.receive(Duration::ZERO)? {
                self.dispatch(r);
            }
            guard.clear_ready();
        }
    }
}
