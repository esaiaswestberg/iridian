//! MIDI devices, which can come and go.

#[cfg(target_os = "macos")]
#[path = "midi/core_midi.rs"]
mod backend;
#[cfg(not(target_os = "macos"))]
#[path = "midi/unsupported.rs"]
mod backend;
mod parser;

use std::{
    io,
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
};

use regex::Regex;

pub use parser::Parser;

/// A device that is wanted.
#[derive(Clone, Debug)]
pub struct Device {
    /// What it is called here.
    pub name: String,
    pub matcher: Matcher,
}

/// How a device is recognised. If there are several, such as several ports of one device, they count
/// as one.
#[derive(Clone, Debug)]
pub enum Matcher {
    /// By its exact name.
    Name(String),
    /// By a pattern that is found in its name.
    Pattern(Regex),
}

impl Matcher {
    fn matches(&self, name: &str) -> bool {
        match self {
            Self::Name(expected) => name == expected,
            Self::Pattern(pattern) => pattern.is_match(name),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Name(a), Self::Name(b)) => a == b,
            (Self::Pattern(a), Self::Pattern(b)) => a.as_str() == b.as_str(),
            _ => false,
        }
    }
}

/// What happens with a device. `device` is its name here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// It can be used from now on, or more of it can.
    Connected {
        device: String,
    },
    Disconnected {
        device: String,
    },
    /// It is wanted, but not there. The names of those that are.
    Missing {
        device: String,
        available: Vec<String>,
    },
    /// It has sent a whole message.
    Message {
        device: String,
        data: Vec<u8>,
    },
    /// Something went wrong.
    Problem(String),
}

type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

enum Request {
    Devices(Vec<Device>),
    Send {
        device: String,
        data: Vec<u8>,
    },
    /// Devices may have come or gone.
    Scan,
    Stop,
}

/// Connects to MIDI devices. Ends when dropped.
pub struct Midi {
    requests: Sender<Request>,
}

impl Midi {
    /// `on_event` is called from other threads, so it should not wait.
    pub fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> io::Result<Self> {
        let (requests, rx) = mpsc::channel();
        let on_event: OnEvent = Arc::new(on_event);
        // The system may take its time, so it is only ever called from there.
        std::thread::Builder::new().name("midi".into()).spawn({
            let requests = requests.clone();
            move || backend::run(requests, &rx, on_event)
        })?;
        Ok(Self { requests })
    }

    /// Sets which devices are wanted. Nothing happens to those that were already.
    pub fn set_devices(&self, devices: Vec<Device>) {
        let _ = self.requests.send(Request::Devices(devices));
    }

    /// Sends a message, if the device is there.
    pub fn send(&self, device: &str, data: Vec<u8>) {
        let device = device.to_owned();
        let _ = self.requests.send(Request::Send { device, data });
    }
}

impl Drop for Midi {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Stop);
    }
}
