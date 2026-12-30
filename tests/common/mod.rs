#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cec_playback::{
    Device, Error, Event, LogicalAddr, Message, Options, PhysAddr, Received, State, Transport,
};

/// A scripted transport: `receive` pops queued items (or sleeps briefly and
/// returns `None`), `transmit` records messages.
#[derive(Default)]
pub struct FakeTransport {
    pub state: Mutex<State>,
    pub sent: Mutex<Vec<Message>>,
    pub incoming: Mutex<VecDeque<Result<Received, Error>>>,
}

impl FakeTransport {
    pub fn with_state(state: State) -> Arc<Self> {
        Arc::new(FakeTransport {
            state: Mutex::new(state),
            ..Default::default()
        })
    }

    pub fn take(&self) -> Vec<Message> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }

    pub fn push(&self, r: Result<Received, Error>) {
        self.incoming.lock().unwrap().push_back(r);
    }
}

impl Transport for FakeTransport {
    fn receive(&self, timeout: Duration) -> Result<Option<Received>, Error> {
        match self.incoming.lock().unwrap().pop_front() {
            Some(r) => r.map(Some),
            None => {
                std::thread::sleep(timeout.min(Duration::from_millis(5)));
                Ok(None)
            }
        }
    }

    fn transmit(&self, msg: &Message) -> Result<(), Error> {
        self.sent.lock().unwrap().push(msg.clone());
        Ok(())
    }

    fn state(&self) -> State {
        *self.state.lock().unwrap()
    }
}

pub const CONNECTED: State = State {
    phys: PhysAddr(0x1000),
    logical: LogicalAddr::PLAYBACK_1,
};

pub fn new_test_device(
    opts: Options,
) -> (
    Device<Arc<FakeTransport>>,
    Arc<FakeTransport>,
    Receiver<Event>,
) {
    let ft = FakeTransport::with_state(CONNECTED);
    let (tx, rx) = mpsc::sync_channel(32);
    let d = Device::new(ft.clone(), opts, tx);
    d.handle_state(ft.state());
    (d, ft, rx)
}

pub fn drain(rx: &Receiver<Event>) -> Vec<Event> {
    rx.try_iter().collect()
}

/// Frames as captured from a Samsung TV (initiator 0, us at 4).
pub fn frame(b: &[u8]) -> Message {
    Message::decode(b).expect("valid frame")
}
