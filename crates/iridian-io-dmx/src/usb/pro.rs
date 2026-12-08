//! Enttec's DMX USB Pro protocol, which other makers use too.

use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

use iridian_core::Slots;
use serialport::{ClearBuffer, SerialPort};

use super::{Exchange, Link, UsbKind, WRITE_TIMEOUT};
use crate::OutputError;

const START: u8 = 0x7e;
const END: u8 = 0xe7;
const SEND_DMX: u8 = 6;
/// What has come in, after a byte that says whether some of it was lost.
const RECEIVED: u8 = 5;
const SEND_RDM: u8 = 7;
/// Likewise, when any number of devices can answer.
const SEND_RDM_CALL: u8 = 11;
/// No device has answered.
const RDM_TIMEOUT: u8 = 12;
/// How long to wait for a device to answer: until the interface has sent the last frame, which takes 23 ms, a message and an
/// answer, at up to 4 ms each, and until that has come through USB, which can take 16 ms.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(50);
/// DMXking's own messages, for interfaces with two ports.
const DMXKING_PORTS: &[u8] = &[100, 101];

pub(super) struct ProLink {
    port: Box<dyn SerialPort>,
    /// The message that sends to each port.
    labels: &'static [u8],
}

impl ProLink {
    pub fn open(path: &str, kind: UsbKind, ports: usize) -> Result<Self, OutputError> {
        let speed = match kind {
            // Not a real serial port, but a simulator. They do not have a speed.
            _ if path.starts_with("/dev/ttys") => 0,
            UsbKind::Eurolite => 250_000,
            // Makes no difference.
            _ => 57_600,
        };
        let port = serialport::new(path, speed).timeout(WRITE_TIMEOUT).open();
        let port = port.map_err(|e| OutputError(format!("{path}: {e}")))?;
        let labels = labels(kind, ports);
        Ok(Self { port, labels })
    }
}

impl Link for ProLink {
    fn send(&mut self, ports: &[Option<&Slots>]) -> Result<(), OutputError> {
        for (slots, label) in ports.iter().zip(self.labels) {
            if let Some(slots) = slots {
                self.port.write_all(&channels(*label, slots))?;
            }
        }
        Ok(())
    }

    fn exchange(&mut self, exchange: Exchange, rdm: &[u8]) -> Result<Option<Vec<u8>>, OutputError> {
        // What came in too late the last time. If this fails, so does the rest.
        let _ = self.port.clear(ClearBuffer::Input);
        let label = match exchange {
            Exchange::Call => SEND_RDM_CALL,
            Exchange::Answer | Exchange::Broadcast => SEND_RDM,
        };
        self.port.write_all(&message(label, rdm))?;
        if exchange == Exchange::Broadcast {
            return Ok(None);
        }
        let answer = receive(&mut *self.port, Instant::now() + ANSWER_TIMEOUT);
        self.port
            .set_timeout(WRITE_TIMEOUT)
            .map_err(io::Error::from)?;
        Ok(answer?)
    }
}

/// What devices have sent, if anything.
fn receive(port: &mut dyn SerialPort, until: Instant) -> io::Result<Option<Vec<u8>>> {
    let mut received = Vec::new();
    loop {
        while let Some((label, data)) = next_message(&mut received) {
            match (label, &data[..]) {
                (RDM_TIMEOUT, _) => return Ok(None),
                // Channels, from another controller.
                (RECEIVED, [_, 0, ..]) => {}
                (RECEIVED, [_, rdm @ ..]) if !rdm.is_empty() => return Ok(Some(rdm.to_vec())),
                _ => {}
            }
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        port.set_timeout(left.max(Duration::from_millis(1)))?;
        let mut buffer = [0; 600];
        match port.read(&mut buffer) {
            // It has been unplugged.
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(length) => received.extend_from_slice(&buffer[..length]),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Takes the first complete message out of what came in.
fn next_message(received: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    loop {
        let start = received.iter().position(|byte| *byte == START)?;
        received.drain(..start);
        let [_, label, low, high, rest @ ..] = &received[..] else {
            return None;
        };
        let length = usize::from(u16::from_le_bytes([*low, *high]));
        // No message is longer than a universe.
        if length <= 600 {
            let end = *rest.get(length)?;
            if end == END {
                let result = (*label, rest[..length].to_vec());
                received.drain(..length + 5);
                return Some(result);
            }
        }
        // It only looked like the start of one.
        received.remove(0);
    }
}

impl Drop for ProLink {
    fn drop(&mut self) {
        // Closing would otherwise wait for an interface that is stuck.
        let _ = self.port.clear(ClearBuffer::All);
    }
}

fn labels(kind: UsbKind, ports: usize) -> &'static [u8] {
    match kind {
        // Those with one port may not know the other messages.
        UsbKind::Dmxking if ports > 1 => DMXKING_PORTS,
        _ => &[SEND_DMX],
    }
}

/// A message with a start code of zero and all channels.
fn channels(label: u8, slots: &Slots) -> Vec<u8> {
    let mut data = [0; 513];
    data[1..].copy_from_slice(slots);
    message(label, &data)
}

fn message(label: u8, data: &[u8]) -> Vec<u8> {
    let [low, high] = (data.len() as u16).to_le_bytes();
    let mut message = vec![START, label, low, high];
    message.extend_from_slice(data);
    message.push(END);
    message
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn a_universe_arrives_at_the_other_end_of_a_serial_port() {
        let (ours, mut theirs) = serialport::TTYPort::pair().unwrap();
        theirs.set_timeout(Duration::from_secs(5)).unwrap();
        let mut link = ProLink {
            port: Box::new(ours),
            labels: &[SEND_DMX],
        };
        // Includes the bytes that start and end a message.
        let slots: Slots = std::array::from_fn(|i| i as u8);
        let mut got = [0; 518];
        // It stays open until all is read, as closing discards the rest.
        std::thread::scope(|s| {
            s.spawn(|| link.send(&[Some(&slots)]).unwrap());
            theirs.read_exact(&mut got).unwrap();
        });
        assert_eq!(got[..5], [0x7e, 6, 0x01, 0x02, 0]);
        assert_eq!(got[5..517], slots);
        assert_eq!(got[517], 0xe7);
    }

    #[test]
    fn messages_are_found_among_other_things() {
        let mut received = vec![1, START, 5, 0xff, 0xff];
        let whole = message(5, &[0, 0xcc, START, END, 1]);
        received.extend(&whole);
        received.extend(&whole[..6]);
        let data = vec![0, 0xcc, START, END, 1];
        assert_eq!(next_message(&mut received), Some((5, data.clone())));
        assert_eq!(next_message(&mut received), None);
        received.extend(&whole[6..]);
        assert_eq!(next_message(&mut received), Some((5, data)));
        assert!(received.is_empty());
    }

    #[test]
    fn both_ports_of_a_dmxking_interface_get_their_universe() {
        let (ours, mut theirs) = serialport::TTYPort::pair().unwrap();
        theirs.set_timeout(Duration::from_secs(5)).unwrap();
        let mut link = ProLink {
            port: Box::new(ours),
            labels: labels(UsbKind::Dmxking, 2),
        };
        let mut got = [0; 518 * 2];
        std::thread::scope(|s| {
            s.spawn(|| link.send(&[Some(&[10; 512]), Some(&[20; 512])]).unwrap());
            theirs.read_exact(&mut got).unwrap();
        });
        let (first, second) = got.split_at(518);
        assert_eq!((first[1], first[5]), (100, 10));
        assert_eq!((second[1], second[5]), (101, 20));
        assert_eq!(labels(UsbKind::Dmxking, 1), [6]);
    }
}
