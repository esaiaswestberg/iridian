//! sACN output (ANSI E1.31-2018).

mod discovery;

use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

pub use discovery::Announcer;

use iridian_core::{Frame, Slots, UniverseId};
use socket2::SockRef;
use uuid::Uuid;

use crate::{OutputDriver, OutputError, udp};

pub const PORT: u16 = 5568;
pub const MAX_UNIVERSE: u32 = 63_999;
pub const MAX_PRIORITY: u8 = 200;
pub const DEFAULT_PRIORITY: u8 = 100;

/// Source names longer than this many bytes are cut short.
const MAX_SOURCE_NAME: usize = 63;
const STREAM_TERMINATED: u8 = 0x40;
/// Receivers that stop getting synchronisation packets carry on without.
const FORCE_SYNCHRONIZATION: u8 = 0x20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SacnTarget {
    /// The multicast address of each universe, through the network interface with this address, or
    /// the system's default interface.
    Multicast {
        interface: Option<Ipv4Addr>,
    },
    Unicast(Ipv4Addr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacnConfig {
    pub target: SacnTarget,
    /// Normally [`PORT`].
    pub port: u16,
    /// From 1 to [`MAX_UNIVERSE`].
    pub universes: Vec<UniverseId>,
    /// Up to [`MAX_PRIORITY`]. Receivers follow the source with the highest.
    pub priority: u8,
    pub source_name: String,
    pub cid: Uuid,
    /// Makes receivers show all universes of a frame at the same moment.
    pub sync_universe: Option<u16>,
}

pub struct SacnOutput {
    socket: UdpSocket,
    streams: Arc<Streams>,
    /// For each universe.
    sequences: Vec<u8>,
    sync_sequence: u8,
}

/// What is sent, which the announcer reads.
struct Streams {
    config: SacnConfig,
    /// For each universe, whether it is being sent.
    started: Vec<AtomicBool>,
}

impl SacnOutput {
    pub fn new(config: SacnConfig) -> io::Result<Self> {
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        if config.universes.iter().any(|id| id.get() > MAX_UNIVERSE) {
            return Err(invalid("sACN universes go up to 63999"));
        }
        if config.priority > MAX_PRIORITY {
            return Err(invalid("sACN priorities go up to 200"));
        }
        let count = config.universes.len();
        Ok(Self {
            socket: open(config.target)?,
            streams: Arc::new(Streams {
                started: (0..count).map(|_| AtomicBool::new(false)).collect(),
                config,
            }),
            sequences: vec![0; count],
            sync_sequence: 0,
        })
    }

    fn send_packet(&self, universe: u16, packet: &[u8]) -> io::Result<()> {
        let config = &self.streams.config;
        let to = SocketAddrV4::new(address(config.target, universe), config.port);
        self.socket.send_to(packet, to).map(|_| ())
    }

    fn send_universe(&mut self, index: usize, slots: &Slots, options: u8) -> io::Result<()> {
        let config = &self.streams.config;
        // Checked to be at most 63999.
        let universe = config.universes[index].get() as u16;
        let options = match config.sync_universe {
            Some(_) => options | FORCE_SYNCHRONIZATION,
            None => options,
        };
        let sequence = self.sequences[index];
        self.sequences[index] = sequence.wrapping_add(1);
        let packet = data_packet(config, universe, sequence, options, slots);
        self.send_packet(universe, &packet)
    }

    fn send_frame(&mut self, frame: &Frame) -> io::Result<()> {
        let mut result = Ok(());
        let streams = self.streams.clone();
        for (index, id) in streams.config.universes.iter().enumerate() {
            if let Some(universe) = frame.universe(*id) {
                streams.started[index].store(true, Relaxed);
                // One failure does not keep the other universes from being sent.
                result = result.and(self.send_universe(index, &universe.slots, 0));
            }
        }
        if let Some(universe) = streams.config.sync_universe {
            let packet = sync_packet(&streams.config.cid, universe, self.sync_sequence);
            self.sync_sequence = self.sync_sequence.wrapping_add(1);
            result = result.and(self.send_packet(universe, &packet));
        }
        result
    }
}

impl OutputDriver for SacnOutput {
    fn universes(&self) -> &[UniverseId] {
        &self.streams.config.universes
    }

    fn send(&mut self, frame: &Frame) -> Result<(), OutputError> {
        Ok(self.send_frame(frame)?)
    }

    /// Ends the streams, so that receivers need not wait for a timeout to look for another source.
    fn stop(&mut self) {
        let streams = self.streams.clone();
        for (index, started) in streams.started.iter().enumerate() {
            if started.swap(false, Relaxed) {
                for _ in 0..3 {
                    let _ = self.send_universe(index, &[0; 512], STREAM_TERMINATED);
                }
            }
        }
    }
}

fn open(target: SacnTarget) -> io::Result<UdpSocket> {
    let socket = udp::open(0)?;
    if let SacnTarget::Multicast {
        interface: Some(interface),
    } = target
    {
        SockRef::from(&socket).set_multicast_if_v4(&interface)?;
    }
    Ok(socket)
}

/// Where the packets of a universe go.
fn address(target: SacnTarget, universe: u16) -> Ipv4Addr {
    match target {
        SacnTarget::Multicast { .. } => {
            let [high, low] = universe.to_be_bytes();
            Ipv4Addr::new(239, 255, high, low)
        }
        SacnTarget::Unicast(ip) => ip,
    }
}

/// Writes the part that all packets start with.
fn root_layer(packet: &mut [u8], vector: u32, cid: &Uuid) {
    packet[..16].copy_from_slice(b"\x00\x10\x00\x00ASC-E1.17\x00\x00\x00");
    layer_length(packet, 16);
    packet[18..22].copy_from_slice(&vector.to_be_bytes());
    packet[22..38].copy_from_slice(cid.as_bytes());
}

/// Writes the length of the layer that begins at `start`, which is the rest of the packet.
fn layer_length(packet: &mut [u8], start: usize) {
    let length = 0x7000 | (packet.len() - start) as u16;
    packet[start..start + 2].copy_from_slice(&length.to_be_bytes());
}

fn write_source_name(packet: &mut [u8], name: &str) {
    let name = &name[..name.floor_char_boundary(MAX_SOURCE_NAME)];
    packet[44..44 + name.len()].copy_from_slice(name.as_bytes());
}

fn data_packet(
    config: &SacnConfig,
    universe: u16,
    sequence: u8,
    options: u8,
    slots: &Slots,
) -> [u8; 638] {
    let mut packet = [0; 638];
    root_layer(&mut packet, 4, &config.cid);

    layer_length(&mut packet, 38);
    packet[40..44].copy_from_slice(&2u32.to_be_bytes());
    write_source_name(&mut packet, &config.source_name);
    packet[108] = config.priority;
    packet[109..111].copy_from_slice(&config.sync_universe.unwrap_or(0).to_be_bytes());
    packet[111] = sequence;
    packet[112] = options;
    packet[113..115].copy_from_slice(&universe.to_be_bytes());

    layer_length(&mut packet, 115);
    packet[117..119].copy_from_slice(&[0x02, 0xa1]);
    packet[121..123].copy_from_slice(&1u16.to_be_bytes());
    // The values and the DMX start code, which is 0.
    packet[123..125].copy_from_slice(&513u16.to_be_bytes());
    packet[126..].copy_from_slice(slots);
    packet
}

fn sync_packet(cid: &Uuid, universe: u16, sequence: u8) -> [u8; 49] {
    let mut packet = [0; 49];
    root_layer(&mut packet, 8, cid);
    layer_length(&mut packet, 38);
    packet[40..44].copy_from_slice(&1u32.to_be_bytes());
    packet[44] = sequence;
    packet[45..47].copy_from_slice(&universe.to_be_bytes());
    packet
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use iridian_core::UniverseFrame;

    use super::*;

    const CID: [u8; 16] = *b"0123456789abcdef";

    /// What a receiver reads, with the layout taken from the standard rather than from the sender.
    #[derive(Debug, PartialEq)]
    struct Data {
        source_name: String,
        priority: u8,
        sync: u16,
        sequence: u8,
        options: u8,
        universe: u16,
        slots: Vec<u8>,
    }

    fn u16_at(packet: &[u8], at: usize) -> u16 {
        u16::from_be_bytes([packet[at], packet[at + 1]])
    }

    fn check_root(packet: &[u8], vector: u8) {
        assert_eq!(u16_at(packet, 0), 0x0010, "preamble size");
        assert_eq!(u16_at(packet, 2), 0, "postamble size");
        assert_eq!(&packet[4..16], b"ASC-E1.17\0\0\0");
        assert_eq!(packet[18..22], [0, 0, 0, vector]);
        assert_eq!(packet[22..38], CID);
        for layer in [16, 38] {
            let expected = 0x7000 + packet.len() - layer;
            assert_eq!(usize::from(u16_at(packet, layer)), expected);
        }
    }

    fn parse(packet: &[u8]) -> Data {
        assert_eq!(packet.len(), 638);
        check_root(packet, 4);
        assert_eq!(packet[40..44], [0, 0, 0, 2], "VECTOR_E131_DATA_PACKET");
        assert_eq!(packet[107], 0, "the source name must be terminated");
        assert_eq!(u16_at(packet, 115), 0x7000 + 523);
        assert_eq!(packet[117], 0x02, "VECTOR_DMP_SET_PROPERTY");
        assert_eq!(packet[118], 0xa1);
        assert_eq!(u16_at(packet, 119), 0, "first address");
        assert_eq!(u16_at(packet, 121), 1, "address increment");
        assert_eq!(u16_at(packet, 123), 513, "property count");
        assert_eq!(packet[125], 0, "start code");
        let name = &packet[44..108];
        let name = &name[..name.iter().position(|b| *b == 0).unwrap()];
        Data {
            source_name: String::from_utf8(name.to_vec()).unwrap(),
            priority: packet[108],
            sync: u16_at(packet, 109),
            sequence: packet[111],
            options: packet[112],
            universe: u16_at(packet, 113),
            slots: packet[126..].to_vec(),
        }
    }

    fn receiver() -> UdpSocket {
        let socket = udp::open(0).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
    }

    fn receive(socket: &UdpSocket) -> Vec<u8> {
        let mut buffer = [0; 1500];
        let length = socket.recv(&mut buffer).unwrap();
        buffer[..length].to_vec()
    }

    /// Never leaves the machine.
    fn config(receiver: &UdpSocket, universes: &[u32]) -> SacnConfig {
        let universes = universes.iter().map(|id| UniverseId::new(*id).unwrap());
        SacnConfig {
            target: SacnTarget::Unicast(Ipv4Addr::LOCALHOST),
            port: receiver.local_addr().unwrap().port(),
            universes: universes.collect(),
            priority: 120,
            source_name: "Test show".into(),
            cid: Uuid::from_bytes(CID),
            sync_universe: None,
        }
    }

    fn frame(universes: &[(u32, u8)]) -> Frame {
        let universes = universes.iter().map(|(id, value)| UniverseFrame {
            id: UniverseId::new(*id).unwrap(),
            slots: Arc::new([*value; 512]),
            changed_in: 0,
        });
        Frame {
            universes: universes.collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_data_packet_follows_the_standard() {
        let receiver = receiver();
        let mut output = SacnOutput::new(config(&receiver, &[1, 63_999])).unwrap();
        output
            .send(&frame(&[(1, 128), (2, 9), (63_999, 255)]))
            .unwrap();
        let expected = Data {
            source_name: "Test show".into(),
            priority: 120,
            sync: 0,
            sequence: 0,
            options: 0,
            universe: 1,
            slots: vec![128; 512],
        };
        assert_eq!(parse(&receive(&receiver)), expected);
        let second = parse(&receive(&receiver));
        assert_eq!(second.universe, 63_999);
        assert_eq!(second.slots, [255; 512]);
        output.send(&frame(&[(1, 128)])).unwrap();
        assert_eq!(parse(&receive(&receiver)).sequence, 1);
    }

    #[test]
    fn multicast_goes_to_the_address_of_the_universe() {
        let receiver = receiver();
        // Universe 258 is 1 × 256 + 2.
        receiver
            .join_multicast_v4(&Ipv4Addr::new(239, 255, 1, 2), &Ipv4Addr::LOCALHOST)
            .unwrap();
        let config = SacnConfig {
            target: SacnTarget::Multicast {
                interface: Some(Ipv4Addr::LOCALHOST),
            },
            ..config(&receiver, &[258])
        };
        let mut output = SacnOutput::new(config).unwrap();
        output.send(&frame(&[(258, 77)])).unwrap();
        let data = parse(&receive(&receiver));
        assert_eq!((data.universe, data.slots[0]), (258, 77));
    }

    #[test]
    fn sync_follows_the_data() {
        let receiver = receiver();
        let config = SacnConfig {
            sync_universe: Some(500),
            ..config(&receiver, &[1])
        };
        let mut output = SacnOutput::new(config).unwrap();
        for sequence in 0..2 {
            output.send(&frame(&[(1, 1)])).unwrap();
            let data = parse(&receive(&receiver));
            assert_eq!((data.sync, data.options), (500, 0x20));
            let sync = receive(&receiver);
            assert_eq!(sync.len(), 49);
            check_root(&sync, 8);
            assert_eq!(sync[40..44], [0, 0, 0, 1], "synchronization");
            assert_eq!(sync[44], sequence);
            assert_eq!(u16_at(&sync, 45), 500);
        }
    }

    #[test]
    fn stopping_terminates_only_streams_that_were_started() {
        let receiver = receiver();
        let mut output = SacnOutput::new(config(&receiver, &[1, 2])).unwrap();
        output.send(&frame(&[(2, 50)])).unwrap();
        receive(&receiver);
        output.stop();
        output.stop();
        for sequence in 1..=3 {
            let data = parse(&receive(&receiver));
            assert_eq!((data.universe, data.options), (2, 0x40));
            assert_eq!(data.sequence, sequence);
        }
        receiver
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        assert!(receiver.recv(&mut [0; 1500]).is_err());
    }

    #[test]
    fn long_source_names_are_cut_between_characters() {
        let receiver = receiver();
        let config = SacnConfig {
            source_name: "é".repeat(50),
            ..config(&receiver, &[1])
        };
        SacnOutput::new(config)
            .unwrap()
            .send(&frame(&[(1, 0)]))
            .unwrap();
        assert_eq!(parse(&receive(&receiver)).source_name, "é".repeat(31));
    }

    #[test]
    fn values_outside_the_standard_are_rejected() {
        let receiver = receiver();
        assert!(SacnOutput::new(config(&receiver, &[64_000])).is_err());
        let config = SacnConfig {
            priority: 201,
            ..config(&receiver, &[1])
        };
        assert!(SacnOutput::new(config).is_err());
    }
}
