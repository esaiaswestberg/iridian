//! MIDI and OSC, and what the code is told of them.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use iridian_core::show::{MidiDeclaration, OscArg};
use iridian_io_input::{
    midi::{Device, Event, Matcher, Midi},
    osc::{self, Arg, Listener, Message, Outbox},
};
use iridian_project::{InputsConfig, MidiDeviceConfig};
use iridian_script::{Inbox, Input, LogEntry, LogLevel, MidiState, OscState, OscValue};
use regex::Regex;

use crate::Log;

pub struct Inputs {
    state: Arc<Mutex<State>>,
    log: Arc<Log>,
    /// Nothing until the code uses a device.
    midi: Mutex<Option<Midi>>,
    /// Nothing unless the code wants to receive OSC.
    listener: Mutex<Option<Listening>>,
    /// Nothing until the code sends OSC.
    outbox: Mutex<Option<Outbox>>,
}

struct Listening {
    address: SocketAddr,
    /// Nothing if it did not work.
    listener: Option<Listener>,
}

/// How many addresses are known at most. Anyone can send to any.
const MOST_ADDRESSES: usize = 10_000;

#[derive(Default)]
struct State {
    config: InputsConfig,
    /// Those that the code uses.
    devices: Vec<MidiDeclaration>,
    /// Whether the code wants to receive OSC.
    osc: bool,
    /// Nothing until there is code.
    inbox: Option<Inbox>,
    /// What is known of devices, by name.
    known: HashMap<String, Known>,
    /// The last OSC message to each address, and when it came.
    messages: HashMap<String, (OscState, u64)>,
    /// Goes up with everything that happens.
    changes: u64,
    /// Which load the code is from.
    generation: u64,
    /// Messages that the code may not know of yet, by when they came.
    unseen: VecDeque<(u64, Received)>,
}

/// A message.
#[derive(Clone)]
enum Received {
    /// From the device with this name.
    Midi(String, Vec<u8>),
    /// To this address.
    Osc(String, OscState),
}

/// How many messages wait for new code, if what is running has stopped.
const MOST_UNSEEN: usize = 1000;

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
    pub osc: HashMap<String, OscState>,
    pub changes: u64,
}

impl Inputs {
    pub fn new(log: Arc<Log>) -> Self {
        Self {
            state: Arc::default(),
            log,
            midi: Mutex::default(),
            listener: Mutex::default(),
            outbox: Mutex::default(),
        }
    }

    /// Has the messages that the code has seen remembered. For the thread that runs the code.
    pub fn seen(&self) -> impl Fn(u64, u64) + Send + 'static {
        let state = self.state.clone();
        move |generation, message| {
            let mut state = state.lock().unwrap();
            if state.generation == generation {
                let seen = |(seq, _): &(u64, Received)| *seq <= message;
                while state.unseen.front().is_some_and(seen) {
                    state.unseen.pop_front();
                }
            }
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
        let osc = state.messages.iter();
        let osc = osc.map(|(address, (message, _))| (address.clone(), message.clone()));
        KnownInputs {
            midi: midi.collect(),
            osc: osc.collect(),
            changes: state.changes,
        }
    }

    /// The manifest may have changed.
    pub fn apply(&self, config: &InputsConfig) {
        self.state.lock().unwrap().config = config.clone();
        self.connect();
        self.listen();
    }

    pub fn config(&self) -> InputsConfig {
        self.state.lock().unwrap().config.clone()
    }

    /// The code has been replaced. `changes` is from when it started to load, and
    /// `restart` is whether the code before has stopped by itself.
    pub fn commit(
        &self,
        generation: u64,
        devices: Vec<MidiDeclaration>,
        osc: bool,
        inbox: Inbox,
        changes: u64,
        restart: bool,
    ) {
        let mut state = self.state.lock().unwrap();
        // Those are new to the code.
        let unseen: HashSet<u64> = match restart {
            true => HashSet::new(),
            false => state.unseen.iter().map(|(seq, _)| *seq).collect(),
        };
        let changed_since = |seq: u64| seq > changes && !unseen.contains(&seq);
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
                if changed_since(*changed) {
                    inbox.push(Input::Midi {
                        device: i,
                        data: data.clone(),
                        again: true,
                        seq: *changed,
                    });
                }
            }
        }
        for (address, (message, changed)) in &state.messages {
            if changed_since(*changed) {
                inbox.push(Input::Osc {
                    address: address.clone(),
                    message: message.clone(),
                    again: true,
                    seq: *changed,
                });
            }
        }
        state.devices = devices;
        state.osc = osc;
        state.generation = generation;
        // The code before has not reacted to these. If it was one of them that has stopped it, that
        // must not happen again.
        for (seq, received) in std::mem::take(&mut state.unseen) {
            if !restart && let Some(input) = state.input(received, seq) {
                inbox.push(input);
            }
        }
        state.inbox = Some(inbox);
        drop(state);
        self.connect();
        self.listen();
    }

    /// Receives OSC if the code wants that.
    fn listen(&self) {
        let state = self.state.lock().unwrap();
        let config = &state.config.osc;
        let address = match config.host {
            Some(host) => SocketAddr::new(host, config.port),
            None => osc::any_address(config.port),
        };
        let wanted = state.osc;
        drop(state);
        let mut listening = self.listener.lock().unwrap();
        if !wanted {
            *listening = None;
            return;
        }
        let same = |l: &Listening| l.listener.is_some() && l.address == address;
        if listening.as_ref().is_some_and(same) {
            return;
        }
        // The same port may be wanted again.
        let failed = listening
            .take()
            .is_some_and(|l| l.listener.is_none() && l.address == address);
        let state = self.state.clone();
        let started = Listener::start(address, move |message| {
            state.lock().unwrap().osc_message(message)
        });
        let listener = match started {
            Ok(listener) => {
                let message = format!("Listening for OSC on {}", listener.address());
                self.log.write(LogLevel::Info, message);
                Some(listener)
            }
            Err(error) => {
                // It is tried again with every change.
                if !failed {
                    let message = format!("OSC cannot be received on {address}: {error}");
                    self.log.write(LogLevel::Error, message);
                }
                None
            }
        };
        *listening = Some(Listening { address, listener });
    }

    pub fn send_osc(&self, to: &str, address: &str, args: &[OscArg]) {
        let mut outbox = self.outbox.lock().unwrap();
        if outbox.is_none() {
            let log = self.log.clone();
            match Outbox::start(move |problem| log.write(LogLevel::Warn, problem)) {
                Ok(started) => *outbox = Some(started),
                Err(error) => {
                    let message = format!("OSC cannot be sent: {error}");
                    return self.log.write(LogLevel::Error, message);
                }
            }
        }
        let args = args.iter().map(|arg| match arg {
            OscArg::Int(value) => Arg::Int(*value),
            OscArg::Float(value) => Arg::Float(*value),
            OscArg::Text(text) => Arg::Text(text.clone()),
            OscArg::Bool(value) => Arg::Bool(*value),
        });
        if let Some(outbox) = &*outbox {
            outbox.send(to, address, args.collect());
        }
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

pub fn matcher(config: &InputsConfig, name: &str) -> Matcher {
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
    fn osc_message(&mut self, message: Message) {
        self.changes += 1;
        let Message {
            address,
            args,
            mut from,
        } = message;
        if let Some(port) = self.config.osc.feedback_port {
            from.set_port(port);
        }
        let args = args.into_iter().map(|arg| match arg {
            Arg::Int(value) => OscValue::Number(value.into()),
            Arg::Float(value) => OscValue::Number(value),
            Arg::Text(text) => OscValue::Text(text),
            Arg::Bool(value) => OscValue::Bool(value),
            Arg::Nil => OscValue::Nil,
        });
        let message = OscState {
            args: args.collect(),
            from: from.to_string(),
        };
        if self.messages.len() < MOST_ADDRESSES || self.messages.contains_key(&address) {
            let known = (message.clone(), self.changes);
            self.messages.insert(address.clone(), known);
        }
        self.receive_message(Received::Osc(address, message));
    }

    /// Tells the code about a message that has just come.
    fn receive_message(&mut self, received: Received) {
        let seq = self.changes;
        let Some(input) = self.input(received.clone(), seq) else {
            return;
        };
        if self.unseen.len() == MOST_UNSEEN {
            self.unseen.pop_front();
        }
        self.unseen.push_back((seq, received));
        if let Some(inbox) = &self.inbox {
            inbox.push(input);
        }
    }

    /// What the code is told about a message. Nothing if it does not want to know.
    fn input(&self, received: Received, seq: u64) -> Option<Input> {
        match received {
            Received::Midi(name, data) => Some(Input::Midi {
                device: self.devices.iter().position(|d| d.name == name)?,
                data,
                again: false,
                seq,
            }),
            Received::Osc(address, message) => self.osc.then_some(Input::Osc {
                address,
                message,
                again: false,
                seq,
            }),
        }
    }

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
        self.receive_message(Received::Midi(device.into(), data));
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
