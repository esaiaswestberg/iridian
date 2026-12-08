//! Devices that only pretend to exist, for tests and for trying things out without any.

use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, SocketAddrV4, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serialport::{SerialPort, TTYPort};

use super::{
    Heard, Line, RdmError, Uid,
    message::{self, Class, Message, Request, pid},
};

/// What is wrong with a device.
#[derive(Clone, Debug, Default)]
pub struct Faults {
    /// Is not connected any more.
    pub gone: bool,
    /// Only reacts if all devices are called.
    pub deaf: bool,
    /// Answers calls even if it has been told not to.
    pub never_silent: bool,
    /// Takes its time to answer.
    pub late: Duration,
    /// How many of its next answers get damaged.
    pub damaged: u32,
    /// How often it asks for more time.
    pub busy: u32,
    /// What it does not do.
    pub refuses: Vec<u16>,
    /// Says that it changes something, but does not.
    pub ignores: bool,
    /// How many bytes of data fit into its messages.
    pub short: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct SimulatedDevice {
    pub uid: Uid,
    pub manufacturer: String,
    pub model: String,
    pub label: String,
    pub address: u16,
    /// From 1.
    pub personality: u8,
    /// Their names, and how many channels they have.
    pub personalities: Vec<(String, u16)>,
    pub identifying: bool,
    /// What it measures, in tenths of a degree.
    pub temperature: Option<i16>,
    /// What it has to say: how bad it is, and the number of what.
    pub messages: Vec<(u8, u16)>,
    pub faults: Faults,
    /// What it has been told to change.
    pub changes: Vec<(u16, Vec<u8>)>,
    /// How often it was asked.
    pub asked: usize,
    muted: bool,
    /// How much of a long answer it has given.
    given: usize,
}

impl SimulatedDevice {
    /// Its answer to a message, if it has one.
    fn answer(&mut self, message: &Message) -> Option<Message> {
        if self.faults.gone {
            return None;
        }
        let for_all = message.to.is_broadcast();
        if message.class == Class::Discovery as u8 {
            match message.pid {
                pid::DISC_UN_MUTE => self.muted = false,
                pid::DISC_MUTE if !self.faults.deaf => self.muted = !self.faults.never_silent,
                _ => return None,
            }
        }
        if for_all || self.faults.deaf {
            return None;
        }
        self.asked += 1;
        let (kind, data) = if message.class == Class::Discovery as u8 {
            (message::ACK, vec![0, 0])
        } else if self.faults.busy > 0 {
            self.faults.busy -= 1;
            if message.class == Class::Set as u8 {
                // It does it all the same.
                let _ = self.result(message);
            }
            (message::ACK_TIMER, vec![0, 1])
        } else if self.faults.refuses.contains(&message.pid) {
            (message::NACK, vec![0, 0])
        } else {
            match self.result(message) {
                Ok(data) => self.part(data),
                Err(reason) => (message::NACK, reason.to_be_bytes().into()),
            }
        };
        Some(Message {
            to: message.from,
            from: self.uid,
            transaction: message.transaction,
            kind,
            queued: 0,
            sub_device: 0,
            class: message.class + 1,
            pid: message.pid,
            data,
        })
    }

    /// As much of an answer as fits.
    fn part(&mut self, data: Vec<u8>) -> (u8, Vec<u8>) {
        let size = self.faults.short.unwrap_or(message::MAX_DATA).max(1);
        let rest = &data[self.given.min(data.len())..];
        if rest.len() > size {
            self.given += size;
            return (message::ACK_OVERFLOW, rest[..size].to_vec());
        }
        self.given = 0;
        (message::ACK, rest.to_vec())
    }

    fn result(&mut self, message: &Message) -> Result<Vec<u8>, u16> {
        const UNKNOWN: u16 = 0;
        const FORMAT: u16 = 1;
        const OUT_OF_RANGE: u16 = 6;
        let personality = |number: u8| {
            let index = usize::from(number).checked_sub(1);
            index.and_then(|index| self.personalities.get(index))
        };
        if message.class == Class::Get as u8 {
            let footprint = personality(self.personality).map_or(0, |(_, footprint)| *footprint);
            return Ok(match message.pid {
                pid::SUPPORTED_PARAMETERS => [
                    pid::DEVICE_MODEL_DESCRIPTION,
                    pid::MANUFACTURER_LABEL,
                    pid::DEVICE_LABEL,
                    pid::DMX_PERSONALITY,
                    pid::DMX_PERSONALITY_DESCRIPTION,
                    pid::SENSOR_DEFINITION,
                    pid::SENSOR_VALUE,
                    pid::STATUS_MESSAGES,
                    pid::STATUS_ID_DESCRIPTION,
                    pid::DEVICE_HOURS,
                ]
                .iter()
                .flat_map(|pid| pid.to_be_bytes())
                .collect(),
                pid::DEVICE_INFO => {
                    let mut data = vec![1, 0, 0x12, 0x34, 1, 1, 0, 0, 1, 0];
                    data.extend(footprint.to_be_bytes());
                    data.extend([self.personality, self.personalities.len() as u8]);
                    data.extend(self.address.to_be_bytes());
                    data.extend([0, 0, u8::from(self.temperature.is_some())]);
                    data
                }
                pid::MANUFACTURER_LABEL => self.manufacturer.clone().into(),
                pid::DEVICE_MODEL_DESCRIPTION => self.model.clone().into(),
                pid::DEVICE_LABEL => self.label.clone().into(),
                pid::SOFTWARE_VERSION_LABEL => b"1.0".into(),
                pid::IDENTIFY_DEVICE => vec![self.identifying.into()],
                pid::DMX_START_ADDRESS => self.address.to_be_bytes().into(),
                pid::DMX_PERSONALITY => vec![self.personality, self.personalities.len() as u8],
                pid::DMX_PERSONALITY_DESCRIPTION => {
                    let number = message.data.first().copied().unwrap_or(0);
                    let (name, footprint) = personality(number).ok_or(OUT_OF_RANGE)?;
                    let mut data = vec![number];
                    data.extend(footprint.to_be_bytes());
                    data.extend(name.as_bytes());
                    data
                }
                pid::SENSOR_DEFINITION if message.data == [0] => {
                    let mut data = vec![0, 0, 1, 1];
                    for value in [-200i16, 1200, 0, 800] {
                        data.extend(value.to_be_bytes());
                    }
                    data.push(0);
                    data.extend(b"Head temperature");
                    data
                }
                pid::SENSOR_VALUE if message.data == [0] => {
                    let [high, low] = self.temperature.unwrap_or_default().to_be_bytes();
                    vec![0, high, low, high, low, high, low, 0, 0]
                }
                pid::STATUS_MESSAGES => {
                    let messages = self.messages.drain(..);
                    let bytes = messages.flat_map(|(severity, id)| {
                        let [high, low] = id.to_be_bytes();
                        [0, 0, severity, high, low, 0, 0, 0, 0]
                    });
                    bytes.collect()
                }
                pid::STATUS_ID_DESCRIPTION => b"The bubbles are out".into(),
                pid::DEVICE_HOURS => 1234u32.to_be_bytes().into(),
                _ => return Err(UNKNOWN),
            });
        }
        self.changes.push((message.pid, message.data.clone()));
        if self.faults.ignores {
            return Ok(vec![]);
        }
        match (message.pid, &message.data[..]) {
            (pid::DEVICE_LABEL, label) => self.label = message::text(label),
            (pid::IDENTIFY_DEVICE, [on @ 0..=1]) => self.identifying = *on == 1,
            (pid::DMX_START_ADDRESS, [high, low]) => {
                let address = u16::from_be_bytes([*high, *low]);
                if !(1..=512).contains(&address) {
                    return Err(OUT_OF_RANGE);
                }
                self.address = address;
            }
            (pid::DMX_PERSONALITY, [number]) => {
                personality(*number).ok_or(OUT_OF_RANGE)?;
                self.personality = *number;
            }
            (pid::IDENTIFY_DEVICE | pid::DMX_START_ADDRESS | pid::DMX_PERSONALITY, _) => {
                return Err(FORMAT);
            }
            _ => return Err(UNKNOWN),
        }
        Ok(vec![])
    }
}

/// A DMX line with devices. Clones are the same line.
#[derive(Clone, Default)]
pub struct SimulatedLine(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    devices: Vec<SimulatedDevice>,
    /// Every which answer gets lost, if any.
    lose_every: Option<usize>,
    answers: usize,
    /// When channels came, and what they were.
    frames: Vec<(Instant, Vec<u8>)>,
}

impl SimulatedLine {
    pub fn add(&self, uid: Uid, model: &str, address: u16, personalities: &[(&str, u16)]) {
        let personalities = personalities.iter();
        self.0.lock().unwrap().devices.push(SimulatedDevice {
            uid,
            manufacturer: "Simulated".into(),
            model: model.into(),
            label: String::new(),
            address,
            personality: 1,
            personalities: personalities
                .map(|(name, footprint)| ((*name).into(), *footprint))
                .collect(),
            identifying: false,
            temperature: None,
            messages: vec![],
            faults: Faults::default(),
            changes: vec![],
            asked: 0,
            muted: false,
            given: 0,
        });
    }

    /// Does something to a device, or looks at it.
    pub fn change<T>(&self, uid: Uid, change: impl FnOnce(&mut SimulatedDevice) -> T) -> T {
        let mut state = self.0.lock().unwrap();
        let device = state.devices.iter_mut().find(|device| device.uid == uid);
        change(device.expect("there is such a device"))
    }

    /// Has every so many answers get lost.
    pub fn lose_every(&self, count: usize) {
        self.0.lock().unwrap().lose_every = Some(count);
    }

    /// When channels came, and what they were.
    pub fn frames(&self) -> Vec<(Instant, Vec<u8>)> {
        self.0.lock().unwrap().frames.clone()
    }

    /// Likewise, and forgets them.
    pub fn take_frames(&self) -> Vec<(Instant, Vec<u8>)> {
        std::mem::take(&mut self.0.lock().unwrap().frames)
    }

    /// What devices have been told to change, and forgets it.
    pub fn take_changes(&self) -> Vec<(Uid, u16, Vec<u8>)> {
        let mut state = self.0.lock().unwrap();
        let devices = state.devices.iter_mut();
        let changes = devices.flat_map(|device| {
            let uid = device.uid;
            device
                .changes
                .drain(..)
                .map(move |(pid, data)| (uid, pid, data))
        });
        changes.collect()
    }

    /// Those that can be found.
    fn uids(&self) -> Vec<Uid> {
        let state = self.0.lock().unwrap();
        let there = state.devices.iter().filter(|device| !device.faults.gone);
        there.map(|device| device.uid).collect()
    }

    fn frame(&self, channels: &[u8]) {
        let frame = (Instant::now(), channels.to_vec());
        self.0.lock().unwrap().frames.push(frame);
    }

    /// What is on the line after a message, and how long that takes.
    fn message(&self, bytes: &[u8]) -> Option<(Duration, Vec<u8>)> {
        let message = Message::parse(bytes)?;
        let mut state = self.0.lock().unwrap();
        if (message.class, message.pid) == (Class::Discovery as u8, pid::DISC_UNIQUE_BRANCH) {
            let uid = |i: usize| -> Option<Uid> {
                Some(Uid::from_bytes(
                    message.data.get(i..i + 6)?.try_into().ok()?,
                ))
            };
            let range = uid(0)?..=uid(6)?;
            let mut heard = Vec::<u8>::new();
            for device in &state.devices {
                if range.contains(&device.uid) && !device.muted && !device.faults.gone {
                    let answer = message::found(device.uid);
                    heard.resize(answer.len(), 0);
                    // Both pull the line.
                    for (all, one) in heard.iter_mut().zip(answer) {
                        *all |= one;
                    }
                }
            }
            return (!heard.is_empty() && !state.lose()).then_some((Duration::ZERO, heard));
        }
        let mut result = None;
        for device in &mut state.devices {
            if message.to == device.uid || message.to.is_broadcast() {
                let answer = device.answer(&message);
                let damaged = answer.is_some() && device.faults.damaged > 0;
                device.faults.damaged -= u32::from(damaged);
                if let Some(answer) = answer {
                    let mut bytes = answer.bytes();
                    if damaged {
                        bytes[20] ^= 0xff;
                    }
                    result = Some((device.faults.late, bytes));
                }
            }
        }
        if result.is_some() && state.lose() {
            return None;
        }
        result
    }
}

impl State {
    /// Whether an answer gets lost.
    fn lose(&mut self) -> bool {
        self.answers += 1;
        self.lose_every
            .is_some_and(|count| self.answers.is_multiple_of(count))
    }
}

/// Without anything in between.
impl Line for SimulatedLine {
    fn call(&mut self, request: &Request) -> Result<Heard, RdmError> {
        Ok(match self.message(&request.bytes()) {
            None => Heard::Nothing,
            Some((_, bytes)) => message::parse_found(&bytes).map_or(Heard::Noise, Heard::One),
        })
    }

    fn broadcast(&mut self, request: &Request) -> Result<(), RdmError> {
        self.message(&request.bytes());
        Ok(())
    }

    fn mute(&mut self, request: &Request) -> Result<bool, RdmError> {
        let answer = self.message(&request.bytes());
        Ok(answer.is_some_and(|(_, bytes)| request.answer(&bytes).is_some()))
    }
}

/// Runs until dropped.
struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    fn start(mut step: impl FnMut() + Send + 'static) -> Self {
        let stop = Arc::<AtomicBool>::default();
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                while !stop.load(Relaxed) {
                    step();
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How long it takes to stop.
const WAIT: Duration = Duration::from_millis(50);

/// An Art-Net node. It only talks to whoever has talked to it.
pub struct SimulatedNode {
    address: SocketAddrV4,
    _running: Running,
}

impl SimulatedNode {
    /// `lines` are by Art-Net universe.
    pub fn start(address: SocketAddrV4, lines: BTreeMap<u16, SimulatedLine>) -> io::Result<Self> {
        let socket = UdpSocket::bind(address)?;
        socket.set_read_timeout(Some(WAIT))?;
        let SocketAddr::V4(address) = socket.local_addr()? else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let step = move || {
            let mut buffer = [0; 1500];
            if let Ok((length, sender)) = socket.recv_from(&mut buffer) {
                for (delay, packet) in react(&buffer[..length], &lines, address) {
                    let socket = socket.try_clone().expect("it can be cloned");
                    let send = move || {
                        std::thread::sleep(delay);
                        let _ = socket.send_to(&packet, sender);
                    };
                    match delay.is_zero() {
                        true => send(),
                        false => drop(std::thread::spawn(send)),
                    }
                }
            }
        };
        Ok(Self {
            address,
            _running: Running::start(step),
        })
    }

    pub fn address(&self) -> SocketAddrV4 {
        self.address
    }
}

/// What a node answers to a packet. It is written according to the specification, and shares nothing with the side that is
/// being tested.
fn react(
    packet: &[u8],
    lines: &BTreeMap<u16, SimulatedLine>,
    address: SocketAddrV4,
) -> Vec<(Duration, Vec<u8>)> {
    if packet.len() < 12 || &packet[..8] != b"Art-Net\0" {
        return vec![];
    }
    let header = |code: u16, length: usize| {
        let mut packet = vec![0; length];
        packet[..8].copy_from_slice(b"Art-Net\0");
        packet[8..10].copy_from_slice(&code.to_le_bytes());
        packet[11] = 14;
        packet
    };
    match (u16::from_le_bytes([packet[8], packet[9]]), packet.len()) {
        // ArtPoll
        (0x2000, _) => {
            let mut reply = header(0x2100, 239);
            reply[10..14].copy_from_slice(&address.ip().octets());
            reply[14..16].copy_from_slice(&address.port().to_le_bytes());
            reply[26..35].copy_from_slice(b"Simulated");
            reply[44..58].copy_from_slice(b"Simulated node");
            // Up to four ports, which have to be in the same sub-net.
            if let Some(first) = lines.keys().next() {
                reply[18] = (first >> 8) as u8;
                reply[19] = (first >> 4 & 0x0f) as u8;
                reply[173] = lines.len().min(4) as u8;
                for (i, universe) in lines.keys().take(4).enumerate() {
                    reply[174 + i] = 0x80;
                    reply[190 + i] = (universe & 0x0f) as u8;
                }
            }
            vec![(Duration::ZERO, reply)]
        }
        // ArtDmx
        (0x5000, 19..) => {
            let universe = u16::from_le_bytes([packet[14], packet[15]]);
            if let Some(line) = lines.get(&universe) {
                line.frame(&packet[18..]);
            }
            vec![]
        }
        // ArtTodRequest
        (0x8000, 24..) => {
            let addresses = packet[24..].iter().take(packet[23].into());
            let replies = addresses.filter_map(|low| {
                let universe = u16::from_be_bytes([packet[21], *low]);
                let uids = lines.get(&universe)?.uids();
                let blocks: Vec<_> = match uids.is_empty() {
                    true => vec![&uids[..]],
                    false => uids.chunks(200).collect(),
                };
                let packets = blocks.into_iter().enumerate().map(|(i, block)| {
                    // ArtTodData
                    let mut reply = header(0x8100, 28);
                    reply[12] = 1;
                    reply[13] = 1;
                    reply[21] = packet[21];
                    reply[23] = *low;
                    reply[24..26].copy_from_slice(&(uids.len() as u16).to_be_bytes());
                    reply[26] = i as u8;
                    reply[27] = block.len() as u8;
                    reply.extend(block.iter().flat_map(|uid| uid.bytes()));
                    (Duration::ZERO, reply)
                });
                Some(packets.collect::<Vec<_>>())
            });
            replies.flatten().collect()
        }
        // ArtRdm
        (0x8300, 25..) => {
            let universe = u16::from_be_bytes([packet[21], packet[23]]);
            let Some(line) = lines.get(&universe) else {
                return vec![];
            };
            let mut message = vec![message::START_CODE];
            message.extend(&packet[24..]);
            let Some((delay, answer)) = line.message(&message) else {
                return vec![];
            };
            let mut reply = header(0x8300, 24);
            reply[12] = 1;
            reply[21] = packet[21];
            reply[23] = packet[23];
            reply.extend(&answer[1..]);
            vec![(delay, reply)]
        }
        _ => vec![],
    }
}

/// An Enttec DMX USB Pro, or a DMXking interface, which behaves the same. Instead of USB, it is on a pseudo-terminal.
pub struct SimulatedPro {
    path: String,
    /// So that it is not hung up when nothing else has it open.
    _ours: TTYPort,
    _running: Running,
}

impl SimulatedPro {
    pub fn start(line: SimulatedLine) -> io::Result<Self> {
        let (mut port, ours) = TTYPort::pair()?;
        port.set_timeout(WAIT)?;
        let path = ours.name().unwrap_or_default();
        let mut received = Vec::new();
        let step = move || {
            let mut buffer = [0; 1024];
            match port.read(&mut buffer) {
                Ok(length) => received.extend(&buffer[..length]),
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(_) => std::thread::sleep(WAIT),
            }
            while let [0x7e, label, low, high, rest @ ..] = &received[..] {
                let length = usize::from(u16::from_le_bytes([*low, *high]));
                if rest.len() <= length {
                    break;
                }
                let (label, data) = (*label, rest[..length].to_vec());
                received.drain(..length + 5);
                let answer = match label {
                    6 | 100 => {
                        line.frame(&data[1..]);
                        None
                    }
                    7 | 11 => line.message(&data),
                    _ => None,
                };
                if let Some((delay, answer)) = answer {
                    // A real one has only one line, too.
                    std::thread::sleep(delay);
                    let mut message = vec![0x7e, 5];
                    message.extend((answer.len() as u16 + 1).to_le_bytes());
                    message.push(0);
                    message.extend(answer);
                    message.push(0xe7);
                    let _ = port.write_all(&message);
                }
            }
            if received.first().is_some_and(|byte| *byte != 0x7e) {
                received.clear();
            }
        };
        Ok(Self {
            path,
            _ours: ours,
            _running: Running::start(step),
        })
    }

    /// What to open.
    pub fn path(&self) -> &str {
        &self.path
    }
}
