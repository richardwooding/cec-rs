//! TV brands: the vendor-specific messages some TVs use in place of, or on
//! top of, standard CEC. Everything here follows libcec's vendor command
//! handlers (`src/libcec/implementations/*CommandHandler.cpp` in
//! <https://github.com/Pulse-Eight/libcec>), trimmed to what a playback
//! device needs, as the Go library does. Only Samsung has been tried on a
//! real TV (with the Go library); the rest are tested against vivid.

use crate::Key;

/// Samsung's IEEE OUI vendor ID (`0x0000F0`), as reported by
/// [`Device::tv_vendor_id`](crate::Device::tv_vendor_id).
pub const VENDOR_SAMSUNG: u32 = 0x0000f0;
/// Toshiba's IEEE OUI vendor ID (`0x000039`).
pub const VENDOR_TOSHIBA: u32 = 0x000039;
/// Philips' IEEE OUI vendor ID (`0x00903E`).
pub const VENDOR_PHILIPS: u32 = 0x00903e;
/// LG's IEEE OUI vendor ID (`0x00E091`).
pub const VENDOR_LG: u32 = 0x00e091;
/// Panasonic's IEEE OUI vendor ID (`0x008045`).
pub const VENDOR_PANASONIC: u32 = 0x008045;

/// Whether [`Options::match_tv_vendor`](crate::Options::match_tv_vendor)
/// claims the TV's vendor ID for a TV of this vendor: the brands libcec
/// imitates (its LG, Panasonic, Toshiba and Philips handlers call
/// `SetVendorId` on the primary device). Not Samsung.
pub(crate) fn imitated_vendor(v: u32) -> bool {
    matches!(
        v,
        VENDOR_LG | VENDOR_PANASONIC | VENDOR_TOSHIBA | VENDOR_PHILIPS
    )
}

/// The 3-byte big-endian vendor ID at the start of `ops`.
pub(crate) fn vendor_from(ops: &[u8]) -> Option<u32> {
    match ops {
        [a, b, c, ..] => Some(u32::from(*a) << 16 | u32::from(*b) << 8 | u32::from(*c)),
        _ => None,
    }
}

// Toshiba (RLCommandHandler.cpp): Top Menu and DVD Menu arrive as
// <Vendor Command With ID> 00 00 39, then 44 <key> for the press and 45
// for the release.
pub(crate) const TOSHIBA_KEY_PRESSED: u8 = 0x44;
pub(crate) const TOSHIBA_KEY_RELEASED: u8 = 0x45;
pub(crate) const TOSHIBA_TOP_MENU: u8 = 0x10;
pub(crate) const TOSHIBA_DVD_MENU: u8 = 0x11;

// LG SimpLink (SLCommandHandler.cpp), carried in <Vendor Command>.
pub(crate) const LG_INIT: u8 = 0x01;
pub(crate) const LG_ACK_INIT: u8 = 0x02;
pub(crate) const LG_POWER_ON: u8 = 0x03;
pub(crate) const LG_CONNECT_REQUEST: u8 = 0x04;
pub(crate) const LG_SET_DEVICE_MODE: u8 = 0x05;
pub(crate) const LG_REQUEST_RECONNECT: u8 = 0x0b;
pub(crate) const LG_REQUEST_POWER_STATUS: u8 = 0xa0;
/// SL_COMMAND_TYPE_HDDRECORDER, sent with the init ack.
pub(crate) const LG_TYPE_HDD_RECORDER: u8 = 0x05;
/// CEC_DEVICE_TYPE_RECORDING_DEVICE, sent as the device mode.
pub(crate) const LG_DEVICE_TYPE_RECORDER: u8 = 0x01;

// Panasonic (VLCommandHandler.cpp).
pub(crate) const PANASONIC_POWER_CHANGE: u8 = 0x20;
pub(crate) const PANASONIC_POWERED_UP: u8 = 0x00;

/// The `<Vendor Command>` libcec sends a Panasonic TV in
/// `SendVendorCommandCapabilities`, "vendor command voodoo that will
/// enable more buttons on the remote".
pub(crate) const PANASONIC_CAPABILITIES: [u8; 12] = [
    0x10, 0x02, 0xff, 0xff, 0x00, 0x05, 0x05, 0x45, 0x55, 0x5c, 0x58, 0x32,
];

/// Whether a Philips TV's repeated press of `k` (it repeats `<User Control
/// Pressed>` with no release while a key is held) is a key held down,
/// rather than a repeat to drop: the "device menu control" keys of CEC
/// 1.3a table 27, as `PHCommandHandler.cpp` lists them.
pub(crate) fn philips_repeatable(k: Key) -> bool {
    let c = k.code();
    c <= Key::LeftDown.code()
        || c == Key::Exit.code()
        || (Key::Digit0.code()..=Key::Digit9.code()).contains(&c)
        || (Key::Blue.code()..=Key::F5.code()).contains(&c)
}

/// A vendor's name for logs: the brand, or the ID in hex.
pub(crate) fn vendor_name(v: u32) -> String {
    match v {
        VENDOR_SAMSUNG => "Samsung".into(),
        VENDOR_TOSHIBA => "Toshiba".into(),
        VENDOR_PHILIPS => "Philips".into(),
        VENDOR_LG => "LG".into(),
        VENDOR_PANASONIC => "Panasonic".into(),
        _ => format!("0x{v:06x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(vendor_name(VENDOR_LG), "LG");
        assert_eq!(vendor_name(VENDOR_SAMSUNG), "Samsung");
        assert_eq!(vendor_name(0x080046), "0x080046");
    }

    #[test]
    fn from_operands() {
        assert_eq!(vendor_from(&[0x00, 0xe0, 0x91]), Some(VENDOR_LG));
        assert_eq!(vendor_from(&[0x00, 0xe0, 0x91, 0x01]), Some(VENDOR_LG));
        assert_eq!(vendor_from(&[0x00, 0xe0]), None);
    }
}
