# Changelog

All notable changes to this crate. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/) (0.x: minor versions may
break the API).

## [Unreleased]

## [0.3.0]

### Changed (breaking)

- `Options` is now `#[non_exhaustive]`: struct literals (`Options {
  wake_tv: true, ..Options::default() }`) no longer compile outside the
  crate. Build it with `Options::default()` and the new `with_osd_name`,
  `with_wake_tv`, `with_volume_target` and `with_match_tv_vendor`
  setters; new options will no longer be breaking changes. The fields stay
  public for reading.
- The device now sends `<Give Device Vendor ID>` to the TV on connect,
  after `<Give System Audio Mode Status>`; a custom `Transport` sees one
  more frame.

### Added

- TV brands, a port of the Go library's v0.1.5 and v0.1.6. They follow
  libcec's vendor handlers and are tested against vivid only; Samsung is
  the only brand tried on a real TV, with the Go library.
  - Samsung: `<Vendor Remote Button Down/Up>`, which a Samsung (Anynet+)
    sends for some buttons, Return among them, now arrive as key presses
    and releases, as libcec reads them.
  - `Device::tv_vendor_id()`: the TV's vendor ID from its `<Device Vendor
    ID>`, asked for on connect and forgotten on disconnect. New constants
    `VENDOR_SAMSUNG`, `VENDOR_TOSHIBA`, `VENDOR_PHILIPS`, `VENDOR_LG` and
    `VENDOR_PANASONIC`.
  - Toshiba: the Top Menu and DVD Menu buttons, sent as `<Vendor Command
    With ID>`, arrive as `Key::TOP_MENU` and `Key::DVD_MENU` (new
    associated constants, libcec's names for `Key::MediaTopMenu` and
    `Key::MediaContextMenu`; they display as before).
  - Philips: while a key is held the TV repeats its press without a
    release. For navigation, number, colour and Exit keys a repeat is now
    a release and a new press; repeats of other keys are dropped. Only
    when the TV reports Philips.
  - LG: the device answers the SimpLink handshake (init, connect, power
    status) and becomes the active source when the TV powers it on. Only
    when the TV reports LG.
  - Panasonic: the device answers the TV's request, and its power-up
    broadcast, with the capabilities that enable more remote buttons.
    Only when the TV reports Panasonic.
  - `Options::match_tv_vendor` (off by default) claims the TV's vendor ID
    for an LG, Panasonic, Toshiba or Philips TV, which some need before
    they start their handshakes, without reporting a disconnect. It uses
    the new `Transport::set_vendor_id` (default: `Error::Unsupported`,
    logged as a warning), which `Adapter` implements as
    `Adapter::set_vendor_id`: it re-claims the logical address with the
    new vendor ID, retrying `EBUSY` for up to a second, and does nothing
    if the vendor ID is unchanged.
- `read_phys_addr(path)`: a device node's physical address, read without
  opening an `Adapter`. It opens the node read-only, issues
  `CEC_ADAP_G_PHYS_ADDR` and closes it, so nothing is claimed, nothing is
  sent and the mode isn't changed. It is `PhysAddr::INVALID` when no TV is
  connected to that HDMI port, which tells which port of a board with
  several (a Raspberry Pi 4 has two) the TV is on. Open failures are
  `Error::Io` with context `"open"`, ioctl failures `Error::Io` with
  context `"read physical address"`; on other platforms it returns
  `Error::Unsupported`. A port of the Go library's `ReadPhysAddr`.
  (Prepared as 0.2.1, never released.)

## [0.2.0]

### Added

- Volume: `Device::volume_up`, `Device::volume_down` and `Device::mute`
  press and release the volume keys (`<User Control Pressed>` with
  `Key::VolumeUp`, `Key::VolumeDown` or `Key::Mute`, then `<User Control
  Released>`). They go to the audio system (logical address 5) if one has
  been seen on the bus, otherwise to the TV. `Options::volume_target`
  (`VolumeTarget::Auto`, the default, `Tv` or `AudioSystem`) overrides
  that. Follows the CEC specification; not yet tried against a real TV or
  soundbar.
- `Device::audio_system_present`: whether a message from logical address 5
  has been received since the HDMI link came up. On connect the device
  sends `<Give System Audio Mode Status>` to address 5 to find out.
- `LogicalAddr::AUDIO_SYSTEM`, and named `Opcode`s for `<Set System Audio
  Mode>`, `<Give System Audio Mode Status>` and `<System Audio Mode
  Status>`. The device still feature-aborts the first two when they are
  addressed to it, as it did when they were `Opcode::Other`.
- `abi`: the kernel's audio-system device type constants.

### Changed

- **Breaking:** `Options` has a new public field, `volume_target`, so code that builds
  `Options` with every field named (no `..Options::default()`) must add it.

## [0.1.2]

### Added

- `abi` feature (off by default): the `abi` module makes public the kernel
  CEC uAPI mirror the crate uses internally: the `#[repr(C)]` structs
  `CecMsg`, `CecLogAddrs`, `CecEvent` (with `CecEvent::state_change` and
  `CecEvent::lost_msgs` decoding its payload union into
  `CecEventStateChange` and `CecEventLostMsgs`), the CEC constants
  (including the TV ones and every `CEC_TX_STATUS_*`/`CEC_RX_STATUS_*`
  flag), the ioctl request numbers, and `V4l2Control`/`VIDIOC_S_CTRL` for
  hotplugging vivid's emulated HDMI link. For test benches that drive
  `/dev/cecN` directly; its stability follows the kernel ABI. Builds on
  every platform and needs no newer Rust than the crate (1.74).
- `Key::ALL` (and `Opcode::ALL`): every named variant, in code order.
  Together with the existing `name()`, this lets bindings build their key
  table from the crate instead of copying it.
- `Device::state()`: the current physical and logical address, without
  going through `transport()`.

### Changed

- The vivid integration tests' TV emulator uses the same ABI definitions
  instead of its own copies of the TV constants and the V4L2 control.

## [0.1.1] - 2026-12-30

### Fixed

- The `Device` takes its OSD name from the adapter, so the name given to
  `Adapter::open` is the one the TV shows and the `Device` answers with.

## [0.1.0] - 2026-12-30

First release: a Rust port of
[github.com/richardwooding/cec](https://github.com/richardwooding/cec).

[Unreleased]: https://github.com/richardwooding/cec-rs/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/richardwooding/cec-rs/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/richardwooding/cec-rs/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/richardwooding/cec-rs/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/richardwooding/cec-rs/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/richardwooding/cec-rs/releases/tag/v0.1.0
