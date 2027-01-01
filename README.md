# cec-playback

[![CI](https://github.com/richardwooding/cec-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/richardwooding/cec-rs/actions/workflows/ci.yml)
[![vivid](https://github.com/richardwooding/cec-rs/actions/workflows/vivid.yml/badge.svg)](https://github.com/richardwooding/cec-rs/actions/workflows/vivid.yml)
[![crates.io](https://img.shields.io/crates/v/cec-playback.svg)](https://crates.io/crates/cec-playback)
[![docs.rs](https://img.shields.io/docsrs/cec-playback)](https://docs.rs/cec-playback)

A small HDMI-CEC playback device for Linux, in Rust, with no libcec. It
drives the kernel's CEC framework (`/dev/cecN`) with ioctls, so there is no
C library to install or link, no bindgen and no build script: it
cross-compiles like any Rust crate and works with any adapter that has a
kernel driver: the Raspberry Pi's HDMI ports, other single-board computers,
and Pulse-Eight USB adapters (`pulse8-cec`).

```toml
[dependencies]
cec-playback = "0.3"
```

A Rust port of the Go package
[github.com/richardwooding/cec](https://github.com/richardwooding/cec), with
the same scope and behaviour.

## What it does

A `Device` claims a playback logical address and handles what a media
player needs:

- **Remote keys:** the TV forwards its remote's buttons; you get a press and
  a release event for each, as a `Key` (`Key::Select`, `Key::Up`,
  `Key::RootMenu`, `Key::Back`, `Key::Play`…). Codes without a name arrive
  as `Key::Other(code)`. Samsung TVs send some buttons, Return among them,
  as vendor remote buttons; those arrive as keys too, as do a few other
  brands' quirks (see [TV brands](#tv-brands)).
- **One Touch Play:** wake the TV and switch it to your input, on demand
  (`one_touch_play`) or automatically when the TV is connected
  (`Options::wake_tv`).
- **Standby:** put the TV to sleep (`standby_tv`), and get `Event::Standby`
  when the TV goes to standby.
- **Active source:** `Event::ActiveSource` / `Event::InactiveSource` when the
  TV switches to or away from your input; `is_active()` reports the current
  state.
- **Volume:** `volume_up`, `volume_down` and `mute` press and release
  the volume keys on the audio system, or on the TV when there is none
  (see [Volume](#volume)).
- **Connection:** `Event::Connected` / `Event::Disconnected` as the HDMI link
  comes and goes (the TV is turned off and on, the cable is replugged).
- Answers the TV's queries: OSD name (the name the TV shows for your
  device), power status and menu status, and feature-aborts the rest.

It isn't a full libcec replacement: no recording devices, tuners or bus
scanning, and audio-system support is limited to the volume keys (no
System Audio Control, no volume level or mute status).

## Example

```rust
use std::sync::{mpsc, Arc};
use cec_playback::{Adapter, Device, Event, Options, StopToken};

fn main() -> Result<(), cec_playback::Error> {
    let adapter = Adapter::open("/dev/cec0", "Living room")?;
    let (tx, events) = mpsc::sync_channel(32);
    let opts = Options::default().with_wake_tv(true);
    let device = Arc::new(Device::new(adapter, opts, tx));

    let stop = StopToken::new();
    std::thread::spawn({
        let (device, stop) = (device.clone(), stop.clone());
        move || device.run(&stop)
    });

    for ev in events {
        match ev {
            Event::Key { key, pressed: true } => println!("pressed {key}"),
            Event::Standby => println!("the TV went to standby"),
            _ => {}
        }
    }
    Ok(())
}
```

The name passed to `Adapter::open` (at most 14 bytes, default `Linux`) is
the name the TV shows: the kernel answers the TV's `<Give OSD Name>` with
it, and the `Device` takes it from the adapter, so you give it once.
`Options` is `#[non_exhaustive]`: build it with `Options::default()` and
the `with_*` setters (`with_osd_name`, `with_wake_tv`,
`with_volume_target`, `with_match_tv_vendor`), so that new options don't
break your code. `Options::osd_name` is for your own `Transport`s; if you set it to
something else with an `Adapter`, the adapter's name still wins and
`Device::new` logs a warning.

`Device::run` blocks in a `poll()` loop; `StopToken::stop` makes it return
within 250 ms. The device is `Sync`, so other threads can call
`one_touch_play` or `standby_tv` while it runs. Events go to anything that
implements `EventSink`: a `std::sync::mpsc` sender (a full `SyncSender`
drops events with a warning rather than blocking), a closure wrapped in
`FnSink`, or, with the `tokio` feature, a tokio mpsc sender.

With the `tokio` feature, `Device::<Adapter>::run_async` waits on the
device with tokio's `AsyncFd` instead of a thread; cancel it by dropping
the future.

`Key::ALL` lists every named key in code order, and `Key::name()` gives a
key's name from the CEC specification (`None` for `Key::Other`), e.g. to
build a key table for a UI or another language's bindings.
`Device::state()` returns the current physical and logical address.

## Which HDMI port?

A board can have more than one HDMI port, each with its own CEC device (a
Raspberry Pi 4 has `/dev/cec0` and `/dev/cec1`). `read_phys_addr(path)`
reads a device's physical address without claiming anything or sending on
the bus; it is `PhysAddr::INVALID` (`f.f.f.f`) when no TV is connected to
that port:

```rust
use cec_playback::{read_phys_addr, PhysAddr};

for entry in std::fs::read_dir("/dev")? {
    let path = entry?.path();
    let is_cec = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("cec"));
    if !is_cec {
        continue;
    }
    if let Ok(pa) = read_phys_addr(&path) {
        if pa != PhysAddr::INVALID {
            println!("the TV is on {} at {pa}", path.display());
        }
    }
}
```

An open failure is an `Error::Io` with context `"open"` (the errno is in
the source, as with `Adapter::open`); on other platforms it returns
`Error::Unsupported`. The Go library's `ReadPhysAddr`, which this mirrors,
was checked on a Raspberry Pi 4 with the TV on the second port; this port
is tested against vivid.

## Volume

`volume_up()`, `volume_down()` and `mute()` each send `<User Control
Pressed>` with the key (Volume Up, Volume Down or Mute), then `<User
Control Released>`, as a remote would. Mute is a toggle. Like
`standby_tv`, they don't wait for an answer; a failed transmission is
logged at `debug`.

Where the keys go follows the CEC specification: to the audio system
(logical address 5, an AV receiver or soundbar) if one is on the bus,
otherwise to the TV (address 0), which usually passes them on to an ARC
soundbar itself. The device learns of an audio system from any message the
audio system sends, and asks once each time it connects (`<Give System
Audio Mode Status>` to address 5). `audio_system_present()` says whether
it has seen one; losing the HDMI link forgets it. `Options::volume_target`
overrides the choice: `VolumeTarget::Auto` (the default),
`VolumeTarget::Tv` or `VolumeTarget::AudioSystem`.

```rust
let opts = Options::default().with_volume_target(VolumeTarget::Tv);
// ...
device.volume_up();
```

Caveat: this follows the CEC specification but hasn't been tried against
a real TV or soundbar yet, and TVs and soundbars differ in what they
accept. If the keys do nothing, try the other target.

## TV brands

Some TVs send remote keys, or expect a handshake, in their own
vendor-specific way. The `Device` asks the TV for its vendor ID each time
it connects (`tv_vendor_id()` reports it, as `VENDOR_LG`, `VENDOR_SAMSUNG`
and so on, or `None` until the TV answers) and handles these, following
[libcec](https://github.com/Pulse-Eight/libcec)'s vendor handlers:

| TV | What the `Device` does | Automatic? |
| --- | --- | --- |
| Samsung (Anynet+) | Reads `<Vendor Remote Button Down/Up>` as key presses and releases: Return arrives as `Key::Back`. | Yes |
| Toshiba | Reads the Top Menu and DVD Menu buttons, which arrive as vendor commands, as `Key::TOP_MENU` and `Key::DVD_MENU` (libcec's names for `Key::MediaTopMenu` and `Key::MediaContextMenu`, which they equal and display as). | Yes |
| Philips | The TV repeats a held key's press without a release, and some keys (Info) keep repeating after one press. For navigation, number, colour and Exit keys a repeat becomes a release and a new press; repeats of other keys are dropped. | Yes, when the TV reports Philips |
| LG (SimpLink) | Answers the SimpLink handshake: init, connect and power-status requests. When the TV asks to power the device on, it becomes the active source. | When the TV reports LG; the TV may only start SimpLink with `match_tv_vendor` |
| Panasonic | Answers the TV's request, and its power-up broadcast, with the capabilities that enable more buttons on its remote. | When the TV reports Panasonic; may need `match_tv_vendor` |

`Options::match_tv_vendor` (off by default,
`Options::default().with_match_tv_vendor(true)`) makes the device claim
the TV's vendor ID for an LG, Panasonic, Toshiba or Philips TV, as libcec
does: some of these only start their handshakes with a device of their
own brand. The adapter drops and re-claims its logical address to do so
(`Adapter::set_vendor_id`), which the `Device` doesn't report as a
disconnect; vivid can hand out the next playback address (8 instead of 4)
on that claim. A custom `Transport` needs to implement
`Transport::set_vendor_id` for the option to work; the default returns
`Error::Unsupported`, and the device logs a warning.

Other TVs are unaffected: without the TV reporting that vendor, these
vendor commands are ignored as before.

Only Samsung has been tried with a real TV, and that was with the Go
library this crate ports; this crate's quirks follow libcec's handlers
and the Go library, and have been tested only against vivid, so reports
are welcome. Compared with libcec this is simpler: an LG power-on claims
the active source at once instead of after 3 s, the device always reports
its power as on (libcec sometimes says standby or "turning on" to an LG),
and libcec's timers and power-state tracking for these brands are left
out.

## The kernel ABI (`abi` feature)

The `abi` feature makes public the crate's mirror of the kernel's CEC uAPI
as `cec_playback::abi`: the `#[repr(C)]` structs (`CecMsg`,
`CecLogAddrs`, `CecEvent` and its payloads), the constants and the ioctl
request numbers, plus `V4l2Control` and `VIDIOC_S_CTRL` for hotplugging
vivid's emulated HDMI link. It is for test benches and tools that drive
`/dev/cecN` themselves (such as a TV emulator); its stability follows the
kernel ABI rather than this crate's API. The structs build everywhere;
issuing the ioctls is up to you, and Linux-only.

```toml
[dev-dependencies]
cec-playback = { version = "0.3", features = ["abi"] }
```

[`examples/remote.rs`](examples/remote.rs) prints the keys you press:

```sh
cargo run --example remote -- --wake
```

## Cross-compiling for a Raspberry Pi

For 64-bit Raspberry Pi OS:

```sh
rustup target add aarch64-unknown-linux-gnu
# A linker for the target, e.g. on Debian/Ubuntu:
#   sudo apt install gcc-aarch64-linux-gnu
# and in .cargo/config.toml:
#   [target.aarch64-unknown-linux-gnu]
#   linker = "aarch64-linux-gnu-gcc"
cargo build --release --target aarch64-unknown-linux-gnu --example remote
scp target/aarch64-unknown-linux-gnu/release/examples/remote pi.local:
ssh pi.local ./remote --wake
```

[`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild) or
[`cross`](https://github.com/cross-rs/cross) avoid installing a separate
linker (`cargo zigbuild --release --target aarch64-unknown-linux-gnu`).
Use `armv7-unknown-linux-gnueabihf` for 32-bit Raspberry Pi OS.

## Requirements

- Linux with the CEC framework (`CONFIG_CEC_CORE`, present in Raspberry Pi
  OS and most distribution kernels) and a CEC device node, usually
  `/dev/cec0`. On a Raspberry Pi 4 or 5 that's the HDMI port nearest the
  power socket.
- Read/write access to the device: on Raspberry Pi OS, membership of the
  `video` group.
- Nothing else may hold the adapter in exclusive mode: stop `cec-client`,
  Kodi or other CEC software first.
- Rust 1.74 or later (the `tokio` feature follows tokio's MSRV, currently
  1.85; the `abi` feature needs nothing newer).

On other platforms `Adapter::open` returns `Error::Unsupported`. The message
types and `Device` still build, so you can test your code with your own
`Transport`.

## Testing against vivid

`cargo test` runs the protocol logic against a fake transport. The crate
also has integration tests that drive the real Linux adapter code against
the kernel's [`vivid`](https://docs.kernel.org/admin-guide/media/vivid.html)
test driver, which can emulate an HDMI input and an HDMI output, each with
a CEC adapter, wired to each other. A small TV emulator (raw ioctls on the
input's adapter, logical address 0, physical address 0.0.0.0) talks to a
`Device` on the output's adapter (1.0.0.0) and checks the address claim,
OSD name, power and menu status replies, remote keys, active source
tracking, standby, One Touch Play, the volume keys (to the TV, and to an
audio system the emulator claims as a second logical address), the
TV-brand quirks (with the emulator claiming a vendor ID, and
`match_tv_vendor` re-claiming the playback address), `<Feature Abort>`,
hotplug, `StopToken`
and, with `--features tokio`, `run_async`.

The tests skip themselves unless these are set:

| Variable | Meaning |
|---|---|
| `CEC_TEST_TV` | the HDMI input's CEC node (acts as the TV) |
| `CEC_TEST_PLAYBACK` | the HDMI output's CEC node (the device under test) |
| `CEC_TEST_VIDEO` | optional, for the hotplug tests: the input's capture node |
| `CEC_TEST_CONNECT` | with `CEC_TEST_VIDEO`: the value of its `hdmi_..._is_connected_to` control that connects the output |
| `CEC_TEST_CTRL` | optional: that control's id (default `0x00f0f071`) |
| `CEC_TEST_REQUIRE` | fail instead of skipping when the first two are unset |

On a Linux host with `v4l-utils` and the vivid module (Ubuntu:
`linux-modules-extra-$(uname -r)`):

```sh
eval "$(sudo VIVID_CHMOD=1 scripts/vivid-setup.sh)"
cargo test --all-features --lib vivid -- --test-threads=1
```

`vivid-setup.sh` loads vivid with one HDMI input and one HDMI output,
connects them and prints the variables above. `VIVID_CHMOD=1` makes the
three (virtual) device nodes accessible to your user. The tests take a
lock on the bus, so they don't interfere with each other even without
`--test-threads=1`, but they must not share the adapters with anything else
(such as `cec-ctl --monitor` in follower mode, or a second test run).

From macOS (or anywhere vivid lives in a VM, such as a podman machine),
`scripts/test-vivid.sh` runs them in a `rust:1` container with the device
nodes passed through; it reads the same variables:

```sh
CEC_TEST_TV=/dev/cec0 CEC_TEST_PLAYBACK=/dev/cec1 \
CEC_TEST_VIDEO=/dev/video0 CEC_TEST_CONNECT=2 \
scripts/test-vivid.sh --all-features
```

The CI workflow runs them the same way on `ubuntu-latest`.

## Dependencies

[`log`](https://docs.rs/log) for diagnostics and, on Linux only,
[`libc`](https://docs.rs/libc) for `ioctl` and `poll`. `tokio` is optional.

## Status

v0.x: the API may still change. The Linux adapter has not yet been tested
against real CEC hardware, only against the kernel's virtual vivid adapters
(see above), which run the same kernel CEC core; the protocol logic is covered by unit tests
ported from the Go package (which was tested on a Raspberry Pi 4 with a
Skyworth TV, and against Samsung TV message captures), and the kernel
struct layouts and ioctl numbers are checked by tests. Reports from real
TVs and adapters are welcome.

## Licence

MIT
