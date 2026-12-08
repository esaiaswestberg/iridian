//! Art-Net 4 output and node discovery.
//!
//! Art-Net™ Designed by and Copyright Artistic Licence Engineering Ltd.

mod discovery;
mod packet;
mod rdm;

use std::{io, net::SocketAddrV4, sync::Arc};

use iridian_core::{Frame, UniverseId};

pub use discovery::{ArtNet, Node, TimecodeListener};
pub use packet::{ArtTimecode, PORT};
pub use rdm::ArtNetRdm;

use crate::{OutputDriver, OutputError};

/// Where a universe goes on an Art-Net network: net, sub-net and universe in one 15-bit number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortAddress(u16);

impl PortAddress {
    pub const MAX: u16 = 0x7fff;

    pub fn new(number: u16) -> Option<Self> {
        (number <= Self::MAX).then_some(Self(number))
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtNetConfig {
    /// A node, or a broadcast address.
    pub target: SocketAddrV4,
    pub universes: Vec<(UniverseId, PortAddress)>,
    /// Makes nodes show all universes of a frame at the same moment.
    pub sync: bool,
}

pub struct ArtNetOutput {
    network: Arc<ArtNet>,
    config: ArtNetConfig,
    universes: Vec<UniverseId>,
    sequence: u8,
}

impl ArtNetOutput {
    pub fn new(network: &Arc<ArtNet>, config: ArtNetConfig) -> Self {
        network.add_target(config.target);
        Self {
            network: network.clone(),
            universes: config.universes.iter().map(|(id, _)| *id).collect(),
            config,
            sequence: 0,
        }
    }
}

impl OutputDriver for ArtNetOutput {
    fn universes(&self) -> &[UniverseId] {
        &self.universes
    }

    fn send(&mut self, frame: &Frame) -> Result<(), OutputError> {
        // 0 would mean that sequence numbers are not used.
        self.sequence = self.sequence % 255 + 1;
        let send = |packet: &[u8]| {
            let sent = self.network.socket().send_to(packet, self.config.target);
            sent.map(|_| ())
        };
        let mut result = Ok(());
        for (id, address) in &self.config.universes {
            if let Some(universe) = frame.universe(*id) {
                let packet = packet::dmx(*address, self.sequence, &universe.slots);
                // One failure does not keep the other universes from being sent.
                result = result.and(send(&packet));
            }
        }
        if self.config.sync {
            result = result.and(send(&packet::SYNC));
        }
        result.map_err(|e: io::Error| OutputError(format!("{}: {e}", self.config.target.ip())))
    }
}

impl Drop for ArtNetOutput {
    fn drop(&mut self) {
        self.network.remove_target(self.config.target);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{Ipv4Addr, UdpSocket},
        time::Duration,
    };

    use iridian_core::{Slots, UniverseFrame};

    use super::*;

    /// A receiver on loopback that reads packets as the specification lays them out, sharing no
    /// code with the sender.
    struct Receiver(UdpSocket);

    #[derive(Debug, PartialEq)]
    struct ArtDmx {
        sequence: u8,
        net: u8,
        sub_uni: u8,
        data: Vec<u8>,
    }

    impl Receiver {
        fn new() -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            Self(socket)
        }

        fn address(&self) -> SocketAddrV4 {
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.0.local_addr().unwrap().port())
        }

        /// The next packet that is not an ArtPoll.
        fn packet(&self) -> Vec<u8> {
            loop {
                let mut buffer = [0; 1500];
                let length = self.0.recv(&mut buffer).unwrap();
                if buffer[8..10] != [0x00, 0x20] {
                    return buffer[..length].to_vec();
                }
            }
        }

        fn dmx(&self) -> ArtDmx {
            let packet = self.packet();
            assert_eq!(&packet[0..8], b"Art-Net\0");
            assert_eq!(packet[8..10], [0x00, 0x50], "OpDmx, low byte first");
            assert_eq!(packet[10..12], [0, 14], "protocol version");
            assert_eq!(packet[16..18], [2, 0], "512, high byte first");
            assert_eq!(packet.len(), 18 + 512);
            ArtDmx {
                sequence: packet[12],
                sub_uni: packet[14],
                net: packet[15],
                data: packet[18..].to_vec(),
            }
        }
    }

    fn frame(universes: &[(u32, Slots)]) -> Frame {
        let universes = universes.iter().map(|(id, slots)| UniverseFrame {
            id: UniverseId::new(*id).unwrap(),
            slots: Arc::new(*slots),
            changed_in: 0,
        });
        Frame {
            universes: universes.collect(),
            ..Default::default()
        }
    }

    fn output(target: SocketAddrV4, universes: &[(u32, u16)], sync: bool) -> ArtNetOutput {
        let universes = universes.iter().map(|(id, address)| {
            (
                UniverseId::new(*id).unwrap(),
                PortAddress::new(*address).unwrap(),
            )
        });
        let config = ArtNetConfig {
            target,
            universes: universes.collect(),
            sync,
        };
        ArtNetOutput::new(&ArtNet::open(0).unwrap(), config)
    }

    #[test]
    fn channel_values_arrive_at_the_mapped_address() {
        let receiver = Receiver::new();
        let mut output = output(receiver.address(), &[(1, 0), (7, 0x1234)], false);
        let mut slots = [0; 512];
        (slots[0], slots[1], slots[511]) = (128, 1, 255);
        // Universe 3 is not mapped, so it must not be sent.
        output
            .send(&frame(&[(1, slots), (3, [9; 512]), (7, [7; 512])]))
            .unwrap();
        let first = receiver.dmx();
        assert_eq!((first.net, first.sub_uni), (0, 0));
        assert_eq!(first.data, slots);
        let second = receiver.dmx();
        assert_eq!((second.net, second.sub_uni), (0x12, 0x34));
        assert_eq!(second.data, [7; 512]);
    }

    #[test]
    fn sequence_numbers_wrap_without_using_zero() {
        let receiver = Receiver::new();
        let mut output = output(receiver.address(), &[(1, 0)], false);
        for i in 0..300 {
            output.send(&frame(&[(1, [0; 512])])).unwrap();
            assert_eq!(receiver.dmx().sequence, (i % 255 + 1) as u8);
        }
    }

    #[test]
    fn sync_follows_the_last_universe() {
        let receiver = Receiver::new();
        let mut output = output(receiver.address(), &[(1, 0), (2, 1)], true);
        output
            .send(&frame(&[(1, [1; 512]), (2, [2; 512])]))
            .unwrap();
        receiver.dmx();
        receiver.dmx();
        assert_eq!(
            receiver.packet(),
            b"Art-Net\0\x00\x52\x00\x0e\x00\x00",
            "OpSync"
        );
    }

    #[test]
    fn addresses_are_15_bit() {
        assert!(PortAddress::new(0x7fff).is_some());
        assert!(PortAddress::new(0x8000).is_none());
    }

    #[test]
    fn an_unreachable_target_is_an_error() {
        let mut output = output("127.0.0.1:0".parse().unwrap(), &[(1, 0)], false);
        assert!(output.send(&frame(&[(1, [0; 512])])).is_err());
    }
}
