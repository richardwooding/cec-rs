use std::convert::Infallible;
use std::path::Path;
use std::time::Duration;

use crate::{Error, Message, PhysAddr, Received, State, Transport};

/// Always fails with [`Error::Unsupported`] on non-Linux platforms.
pub fn read_phys_addr(path: impl AsRef<Path>) -> Result<PhysAddr, Error> {
    let _ = path;
    Err(Error::Unsupported)
}

/// The Linux CEC adapter. Unavailable on this platform: [`Adapter::open`]
/// always returns [`Error::Unsupported`], and no value of this type can
/// exist.
#[derive(Debug)]
pub struct Adapter {
    never: Infallible,
}

impl Adapter {
    /// Always fails with [`Error::Unsupported`] on non-Linux platforms.
    pub fn open(path: impl AsRef<Path>, osd_name: &str) -> Result<Self, Error> {
        let _ = (path, osd_name);
        Err(Error::Unsupported)
    }

    /// The OSD name the adapter claimed. Unreachable on this platform.
    pub fn osd_name(&self) -> &str {
        match self.never {}
    }

    /// Re-claims the logical address with another vendor ID. Unreachable
    /// on this platform (no `Adapter` can exist); it would return
    /// [`Error::Unsupported`].
    pub fn set_vendor_id(&self, vendor_id: u32) -> Result<(), Error> {
        let _ = vendor_id;
        match self.never {}
    }
}

impl Transport for Adapter {
    fn receive(&self, _timeout: Duration) -> Result<Option<Received>, Error> {
        match self.never {}
    }
    fn transmit(&self, _msg: &Message) -> Result<(), Error> {
        match self.never {}
    }
    fn state(&self) -> State {
        match self.never {}
    }
    fn osd_name(&self) -> Option<&str> {
        match self.never {}
    }
    fn set_vendor_id(&self, _vendor_id: u32) -> Result<(), Error> {
        match self.never {}
    }
}

#[cfg(feature = "tokio")]
impl crate::Device<Adapter> {
    /// Processes messages on a tokio runtime. Unavailable on this
    /// platform (an [`Adapter`] cannot be opened).
    pub async fn run_async(&self) -> Result<(), Error> {
        match self.transport.never {}
    }
}
