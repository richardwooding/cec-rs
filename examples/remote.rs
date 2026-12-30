//! Prints the keys pressed on the TV's remote control.
//!
//! ```sh
//! cargo run --example remote -- --wake
//! ```
//!
//! Options: `--dev /dev/cec0`, `--name "Rust remote"` (max 14 characters),
//! `--wake` (turn the TV on and switch it to this input).
//!
//! The user running it needs read/write access to the CEC device (on
//! Raspberry Pi OS, membership of the "video" group). Stop it with Ctrl-C.

use std::process::ExitCode;
use std::sync::mpsc;

use cec_playback::{Adapter, Device, Event, Options, StopToken};

fn main() -> ExitCode {
    let mut dev = String::from("/dev/cec0");
    let mut name = String::from("Rust remote");
    let mut wake = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dev" => dev = args.next().unwrap_or_default(),
            "--name" => name = args.next().unwrap_or_default(),
            "--wake" => wake = true,
            _ => {
                eprintln!("usage: remote [--dev /dev/cec0] [--name NAME] [--wake]");
                return ExitCode::from(2);
            }
        }
    }

    let adapter = match Adapter::open(&dev, &name) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let (tx, events) = mpsc::sync_channel(32);
    // The device takes its OSD name from the adapter.
    let device = Device::new(
        adapter,
        Options {
            wake_tv: wake,
            ..Options::default()
        },
        tx,
    );
    // The device (and with it the event sender) moves to the thread, so the
    // loop below ends when `run` returns. Ctrl-C ends the process; the
    // kernel closes the device.
    let runner = std::thread::spawn(move || device.run(&StopToken::new()));

    println!("Press keys on the TV remote (Ctrl-C to stop).");
    for ev in events {
        match ev {
            Event::Key { key, pressed: true } => println!("down {key}"),
            Event::Key {
                key,
                pressed: false,
            } => println!("up   {key}"),
            other => println!("{other:?}"),
        }
    }

    match runner.join() {
        Ok(Err(e)) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
        _ => ExitCode::SUCCESS,
    }
}
