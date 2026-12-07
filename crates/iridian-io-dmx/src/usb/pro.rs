//! Enttec's DMX USB Pro protocol, which other makers use too.

use std::io;

use iridian_core::Slots;
use serialport::{ClearBuffer, SerialPort};

use super::{Link, UsbKind, WRITE_TIMEOUT};
use crate::OutputError;

const START: u8 = 0x7e;
const END: u8 = 0xe7;
const SEND_DMX: u8 = 6;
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
            UsbKind::Eurolite => 250_000,
            // Makes no difference.
            UsbKind::EnttecPro | UsbKind::Dmxking => 57_600,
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
                io::Write::write_all(&mut self.port, &message(*label, slots))?;
            }
        }
        Ok(())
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
        UsbKind::EnttecPro | UsbKind::Dmxking | UsbKind::Eurolite => &[SEND_DMX],
    }
}

/// A message with a start code of zero and all channels.
fn message(label: u8, slots: &Slots) -> Vec<u8> {
    let [low, high] = (slots.len() as u16 + 1).to_le_bytes();
    let mut message = vec![START, label, low, high, 0];
    message.extend_from_slice(slots);
    message.push(END);
    message
}

#[cfg(test)]
mod tests {
    use std::{io::Read, time::Duration};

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
