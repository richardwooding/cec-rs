# Changelog

All notable changes to this crate. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/) (0.x: minor versions may
break the API).

## [Unreleased]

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

[Unreleased]: https://github.com/richardwooding/cec-rs/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/richardwooding/cec-rs/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/richardwooding/cec-rs/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/richardwooding/cec-rs/releases/tag/v0.1.0
