use std::fmt;

use crate::code_enum::code_enum;
use crate::Error;

/// Maximum length of a CEC frame in bytes (header, opcode and operands).
pub const MAX_MESSAGE_LEN: usize = 16;

/// A CEC logical address (0–15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalAddr(u8);

impl LogicalAddr {
    /// The TV.
    pub const TV: LogicalAddr = LogicalAddr(0);
    /// The first playback device address.
    pub const PLAYBACK_1: LogicalAddr = LogicalAddr(4);
    /// The audio system (an AV receiver or soundbar).
    pub const AUDIO_SYSTEM: LogicalAddr = LogicalAddr(5);
    /// The address of a device that has not claimed one (as an initiator).
    pub const UNREGISTERED: LogicalAddr = LogicalAddr(15);
    /// The broadcast address (as a destination). Same value as
    /// [`UNREGISTERED`](Self::UNREGISTERED).
    pub const BROADCAST: LogicalAddr = LogicalAddr(15);

    /// Returns the address, or `None` if `addr` is above 15.
    pub const fn new(addr: u8) -> Option<Self> {
        if addr <= 15 {
            Some(LogicalAddr(addr))
        } else {
            None
        }
    }

    /// The address as a number (0–15).
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for LogicalAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A CEC physical address such as 1.0.0.0, encoded as `0x1000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PhysAddr(pub u16);

impl PhysAddr {
    /// Reported while no HDMI sink is connected (f.f.f.f).
    pub const INVALID: PhysAddr = PhysAddr(0xffff);

    /// The address as message operands (big-endian).
    pub const fn to_operands(self) -> [u8; 2] {
        self.0.to_be_bytes()
    }

    /// Reads an address from the first two operands, if there are two.
    pub fn from_operands(operands: &[u8]) -> Option<Self> {
        match operands {
            [hi, lo, ..] => Some(PhysAddr(u16::from_be_bytes([*hi, *lo]))),
            _ => None,
        }
    }
}

impl fmt::Display for PhysAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = self.0;
        write!(
            f,
            "{}.{}.{}.{}",
            p >> 12,
            (p >> 8) & 0xf,
            (p >> 4) & 0xf,
            p & 0xf
        )
    }
}

code_enum! {
    /// A CEC opcode (HDMI-CEC 1.4b / 2.0). Only the opcodes this crate deals
    /// with are named; any other arrives as [`Opcode::Other`].
    pub enum Opcode {
        /// `<Feature Abort>`
        FeatureAbort = 0x00 => "FeatureAbort",
        /// `<Image View On>`
        ImageViewOn = 0x04 => "ImageViewOn",
        /// `<Text View On>`
        TextViewOn = 0x0d => "TextViewOn",
        /// `<Standby>`
        Standby = 0x36 => "Standby",
        /// `<User Control Pressed>`
        UserControlPressed = 0x44 => "UserControlPressed",
        /// `<User Control Released>`
        UserControlReleased = 0x45 => "UserControlReleased",
        /// `<Give OSD Name>`
        GiveOsdName = 0x46 => "GiveOSDName",
        /// `<Set OSD Name>`
        SetOsdName = 0x47 => "SetOSDName",
        /// `<Set System Audio Mode>`
        SetSystemAudioMode = 0x72 => "SetSystemAudioMode",
        /// `<Give System Audio Mode Status>`
        GiveSystemAudioModeStatus = 0x7d => "GiveSystemAudioModeStatus",
        /// `<System Audio Mode Status>`
        SystemAudioModeStatus = 0x7e => "SystemAudioModeStatus",
        /// `<Routing Change>`
        RoutingChange = 0x80 => "RoutingChange",
        /// `<Routing Information>`
        RoutingInformation = 0x81 => "RoutingInformation",
        /// `<Active Source>`
        ActiveSource = 0x82 => "ActiveSource",
        /// `<Give Physical Address>`
        GivePhysicalAddr = 0x83 => "GivePhysicalAddr",
        /// `<Report Physical Address>`
        ReportPhysicalAddr = 0x84 => "ReportPhysicalAddr",
        /// `<Request Active Source>`
        RequestActiveSource = 0x85 => "RequestActiveSource",
        /// `<Set Stream Path>`
        SetStreamPath = 0x86 => "SetStreamPath",
        /// `<Device Vendor ID>`
        DeviceVendorId = 0x87 => "DeviceVendorID",
        /// `<Vendor Command>`
        VendorCommand = 0x89 => "VendorCommand",
        /// `<Vendor Remote Button Down>`
        VendorRemoteButtonDown = 0x8a => "VendorRemoteButtonDown",
        /// `<Vendor Remote Button Up>`
        VendorRemoteButtonUp = 0x8b => "VendorRemoteButtonUp",
        /// `<Give Device Vendor ID>`
        GiveDeviceVendorId = 0x8c => "GiveDeviceVendorID",
        /// `<Menu Request>`
        MenuRequest = 0x8d => "MenuRequest",
        /// `<Menu Status>`
        MenuStatus = 0x8e => "MenuStatus",
        /// `<Give Device Power Status>`
        GiveDevicePowerStatus = 0x8f => "GiveDevicePowerStatus",
        /// `<Report Power Status>`
        ReportPowerStatus = 0x90 => "ReportPowerStatus",
        /// `<Inactive Source>`
        InactiveSource = 0x9d => "InactiveSource",
        /// `<CEC Version>`
        CecVersion = 0x9e => "CECVersion",
        /// `<Get CEC Version>`
        GetCecVersion = 0x9f => "GetCECVersion",
        /// `<Vendor Command With ID>`
        VendorCommandWithId = 0xa0 => "VendorCommandWithID",
        /// `<Give Features>` (CEC 2.0)
        GiveFeatures = 0xa5 => "GiveFeatures",
        /// `<Report Features>` (CEC 2.0)
        ReportFeatures = 0xa6 => "ReportFeatures",
        /// `<Abort>`
        Abort = 0xff => "Abort",
    }
}

/// `<Feature Abort>` reason operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AbortReason {
    /// Unrecognized opcode.
    Unrecognized = 0x00,
    /// Not in correct mode to respond.
    NotInCorrectMode = 0x01,
    /// Cannot provide source.
    CannotProvideSource = 0x02,
    /// Invalid operand.
    InvalidOperand = 0x03,
    /// Refused.
    Refused = 0x04,
    /// Unable to determine.
    UnableToDetermine = 0x05,
}

/// `<Report Power Status>` operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PowerStatus {
    /// On.
    On = 0x00,
    /// Standby.
    Standby = 0x01,
    /// In transition from standby to on.
    StandbyToOn = 0x02,
    /// In transition from on to standby.
    OnToStandby = 0x03,
}

/// `<Menu Status>` operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MenuState {
    /// The device's menu is activated.
    Activated = 0x00,
    /// The device's menu is deactivated.
    Deactivated = 0x01,
}

/// One CEC frame. A message without an opcode is a poll.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// The sender.
    pub initiator: LogicalAddr,
    /// The receiver, or [`LogicalAddr::BROADCAST`].
    pub destination: LogicalAddr,
    /// The opcode; `None` for a poll.
    pub opcode: Option<Opcode>,
    /// The operands (at most 14 bytes on the wire).
    pub operands: Vec<u8>,
}

impl Message {
    /// Builds a message with an opcode.
    pub fn new(from: LogicalAddr, to: LogicalAddr, opcode: Opcode, operands: &[u8]) -> Self {
        Message {
            initiator: from,
            destination: to,
            opcode: Some(opcode),
            operands: operands.to_vec(),
        }
    }

    /// Builds a poll message (header byte only).
    pub fn poll(from: LogicalAddr, to: LogicalAddr) -> Self {
        Message {
            initiator: from,
            destination: to,
            opcode: None,
            operands: Vec::new(),
        }
    }

    /// Whether the message is addressed to everyone.
    pub fn is_broadcast(&self) -> bool {
        self.destination == LogicalAddr::BROADCAST
    }

    /// Serialises the message into `buf`, returning the frame length.
    pub fn encode_into(&self, buf: &mut [u8; MAX_MESSAGE_LEN]) -> Result<usize, Error> {
        buf[0] = (self.initiator.get() << 4) | self.destination.get();
        let Some(op) = self.opcode else {
            if !self.operands.is_empty() {
                return Err(Error::OperandsWithoutOpcode);
            }
            return Ok(1);
        };
        let len = 2 + self.operands.len();
        if len > MAX_MESSAGE_LEN {
            return Err(Error::MessageTooLong(len));
        }
        buf[1] = op.code();
        buf[2..len].copy_from_slice(&self.operands);
        Ok(len)
    }

    /// Serialises the message to wire bytes (at most 16).
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut buf = [0; MAX_MESSAGE_LEN];
        let n = self.encode_into(&mut buf)?;
        Ok(buf[..n].to_vec())
    }

    /// Parses wire bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let (&header, rest) = bytes.split_first().ok_or(Error::EmptyMessage)?;
        if bytes.len() > MAX_MESSAGE_LEN {
            return Err(Error::MessageTooLong(bytes.len()));
        }
        let (opcode, operands) = match rest.split_first() {
            Some((&op, operands)) => (Some(Opcode::from_code(op)), operands.to_vec()),
            None => (None, Vec::new()),
        };
        Ok(Message {
            initiator: LogicalAddr(header >> 4),
            destination: LogicalAddr(header & 0xf),
            opcode,
            operands,
        })
    }
}

impl TryFrom<&[u8]> for Message {
    type Error = Error;

    fn try_from(bytes: &[u8]) -> Result<Self, Error> {
        Message::decode(bytes)
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:X}->{:X}",
            self.initiator.get(),
            self.destination.get()
        )?;
        let Some(op) = self.opcode else {
            return f.write_str(" poll");
        };
        write!(f, " op={:02x}", op.code())?;
        for b in &self.operands {
            write!(f, " {b:02x}")?;
        }
        Ok(())
    }
}
