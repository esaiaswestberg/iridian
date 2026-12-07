//! MIDI devices, and what the code is told of them.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use iridian_core::show::MidiDeclaration;
use iridian_io_input::midi::{Device, Event, Matcher, Midi};
use iridian_project::{InputsConfig, MidiDeviceConfig};
use iridian_script::{Inbox, Input, LogEntry, LogLevel, MidiState};
use regex::Regex;

use crate::Log;

pub struct Inputs {
    state: Arc<Mutex<State>>,
    log: Arc<Log>,
    /// Nothing until the code uses a device.
    midi: Mutex<Option<Midi>>,
}

#[derive(Default)]
struct State {
    config: InputsConfig,
    /// Those that the code uses.
    devices: Vec<MidiDeclaration>,
    /// Nothing until there is code.
    inbox: Option<Inbox>,
    /// What is known of devices, by name.
    known: HashMap<String, Known>,
    /// Goes up with everything that happens.
    changes: u64,
}

#[derive(Default)]
struct Known {
    connected: bool,
    /// When that last changed.
    changed: u64,
    /// The last message of each kind, and when it came.
    messages: HashMap<[u8; 2], (Vec<u8>, u64)>,
}

/// What new code starts with.
pub struct KnownInputs {
    pub midi: HashMap<String, MidiState>,
    pub changes: u64,
}

impl Inputs {
    pub fn new(log: Arc<Log>) -> Self {
        Self {
            state: Arc::default(),
            log,
            midi: Mutex::default(),
        }
    }

    /// What is known now. New code is told of the rest later.
    pub fn snapshot(&self) -> KnownInputs {
        let state = self.state.lock().unwrap();
        let midi = state.known.iter().map(|(name, known)| {
            let messages = known.messages.values();
            let known = MidiState {
                connected: known.connected,
                messages: messages.map(|(message, _)| message.clone()).collect(),
            };
            (name.clone(), known)
        });
        KnownInputs {
            midi: midi.collect(),
            changes: state.changes,
        }
    }

    /// The manifest may have changed.
    pub fn apply(&self, config: &InputsConfig) {
        self.state.lock().unwrap().config = config.clone();
        self.connect();
    }

    /// The code has been replaced. `changes` is from when it started to load.
    pub fn commit(&self, devices: Vec<MidiDeclaration>, inbox: Inbox, changes: u64) {
        let mut state = self.state.lock().unwrap();
        for (i, device) in devices.iter().enumerate() {
            let Some(known) = state.known.get(&device.name) else {
                continue;
            };
            if known.changed > changes {
                let connected = known.connected;
                inbox.push(Input::MidiConnected {
                    device: i,
                    connected,
                });
            }
            for (data, changed) in known.messages.values() {
                if *changed > changes {
                    inbox.push(Input::Midi {
                        device: i,
                        data: data.clone(),
                        // The code before has reacted to it.
                        again: true,
                    });
                }
            }
        }
        state.devices = devices;
        state.inbox = Some(inbox);
        drop(state);
        self.connect();
    }

    /// Sends a message to a device that the code uses, by its position.
    pub fn send(&self, device: usize, data: Vec<u8>) {
        let state = self.state.lock().unwrap();
        let device = state.devices.get(device).map(|d| d.name.clone());
        drop(state);
        if let (Some(device), Some(midi)) = (device, &*self.midi.lock().unwrap()) {
            midi.send(&device, data);
        }
    }

    /// Connects to the devices that the code uses.
    fn connect(&self) {
        let state = self.state.lock().unwrap();
        let devices = state.devices.iter().map(|device| Device {
            name: device.name.clone(),
            matcher: matcher(&state.config, &device.name),
        });
        let devices: Vec<_> = devices.collect();
        drop(state);
        let mut midi = self.midi.lock().unwrap();
        if midi.is_none() {
            if devices.is_empty() {
                return;
            }
            let (state, log) = (self.state.clone(), self.log.clone());
            match Midi::start(move |event| state.lock().unwrap().receive(event, &log)) {
                Ok(started) => *midi = Some(started),
                Err(error) => {
                    let message = format!("MIDI could not be started: {error}");
                    return self.log.write(LogLevel::Error, message);
                }
            }
        }
        if let Some(midi) = &*midi {
            midi.set_devices(devices);
        }
    }
}

fn matcher(config: &InputsConfig, name: &str) -> Matcher {
    match config.midi.get(name) {
        Some(MidiDeviceConfig::Name(name)) => Matcher::Name(name.clone()),
        Some(MidiDeviceConfig::Match { pattern }) => match Regex::new(pattern) {
            Ok(pattern) => Matcher::Pattern(pattern),
            // Has been checked.
            Err(_) => Matcher::Name(pattern.clone()),
        },
        None => Matcher::Name(name.into()),
    }
}

impl State {
    fn receive(&mut self, event: Event, log: &Log) {
        match event {
            Event::Message { device, data } => self.message(&device, data),
            Event::Connected { device } => {
                if self.set_connected(&device, true) {
                    let message = format!("MIDI device '{device}' is connected");
                    log.write(LogLevel::Info, message);
                }
            }
            Event::Disconnected { device } => {
                if self.set_connected(&device, false) {
                    let message = format!("MIDI device '{device}' is no longer connected");
                    log.write(LogLevel::Warn, message);
                }
            }
            Event::Missing { device, available } => {
                self.set_connected(&device, false);
                let mut message = format!("MIDI device '{device}' is not connected");
                if !available.is_empty() {
                    let list: Vec<_> = available.iter().map(|name| format!("'{name}'")).collect();
                    message += &format!(". These are: {}", list.join(", "));
                }
                let declared = self.devices.iter().find(|d| d.name == device);
                log.script(LogEntry {
                    level: LogLevel::Warn,
                    message,
                    location: declared.and_then(|device| device.declared_at.clone()),
                });
            }
            Event::Problem(message) => log.write(LogLevel::Error, message),
        }
    }

    fn message(&mut self, device: &str, data: Vec<u8>) {
        self.changes += 1;
        if let Some((key, state)) = lasting(&data) {
            let known = self.known.entry(device.into()).or_default();
            known.messages.insert(key, (state, self.changes));
        }
        self.tell(device, |device| Input::Midi {
            device,
            data,
            again: false,
        });
    }

    /// Returns whether that is new. The code is told even if it is not, as another part of the device
    /// may have come.
    fn set_connected(&mut self, device: &str, connected: bool) -> bool {
        self.changes += 1;
        let known = self.known.entry(device.into()).or_default();
        let new = known.connected != connected;
        known.connected = connected;
        known.changed = self.changes;
        if !connected {
            // Nobody will let go of these.
            known.messages.retain(|key, _| key[0] & 0xF0 != 0x90);
        }
        self.tell(device, |device| Input::MidiConnected { device, connected });
        new
    }

    fn tell(&self, device: &str, input: impl FnOnce(usize) -> Input) {
        let position = self.devices.iter().position(|d| d.name == device);
        if let (Some(position), Some(inbox)) = (position, &self.inbox) {
            inbox.push(input(position));
        }
    }
}

/// What a message says about the state of a device, if anything, and what it replaces.
fn lasting(data: &[u8]) -> Option<([u8; 2], Vec<u8>)> {
    let &[status, a, b] = data else { return None };
    let channel = status & 0xF;
    match status & 0xF0 {
        0x80 => Some(([0x90 | channel, a], vec![0x90 | channel, a, 0])),
        0x90 | 0xB0 => Some(([status, a], data.into())),
        0xE0 => Some(([status, 0], vec![status, a, b])),
        _ => None,
    }
}
