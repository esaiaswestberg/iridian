//! Art-Net packets.

use std::net::Ipv4Addr;

use iridian_core::Slots;

use super::{PortAddress, rdm::FromNode};
use crate::rdm::{Uid, message::START_CODE};

pub const PORT: u16 = 6454;

/// ArtPoll, asking nodes to identify themselves.
pub const POLL: [u8; 14] = *b"Art-Net\0\x00\x20\x00\x0e\x00\x00";

/// ArtSync, asking nodes to output what they have received.
pub const SYNC: [u8; 14] = *b"Art-Net\0\x00\x52\x00\x0e\x00\x00";

/// ArtDmx, carrying one universe.
pub fn dmx(address: PortAddress, sequence: u8, slots: &Slots) -> [u8; 18 + 512] {
    let mut packet = [0; 18 + 512];
    packet[..8].copy_from_slice(b"Art-Net\0");
    packet[8..12].copy_from_slice(&[0x00, 0x50, 0, 14]);
    packet[12] = sequence;
    packet[14..16].copy_from_slice(&address.get().to_le_bytes());
    packet[16..18].copy_from_slice(&512u16.to_be_bytes());
    packet[18..].copy_from_slice(slots);
    packet
}

/// What all packets about RDM have in common.
fn about_rdm(code: u16, address: PortAddress) -> Vec<u8> {
    let mut packet = vec![0; 24];
    packet[..8].copy_from_slice(b"Art-Net\0");
    packet[8..10].copy_from_slice(&code.to_le_bytes());
    packet[11] = 14;
    let [net, sub_uni] = address.get().to_be_bytes();
    (packet[21], packet[23]) = (net, sub_uni);
    packet
}

/// ArtTodRequest, asking nodes which RDM devices they have found.
pub fn tod_request(address: PortAddress) -> Vec<u8> {
    let mut packet = about_rdm(0x8000, address);
    // How many universes follow.
    let sub_uni = std::mem::replace(&mut packet[23], 1);
    packet.push(sub_uni);
    // Some nodes want room for all that there could be.
    packet.resize(24 + 32, 0);
    packet
}

/// ArtTodControl, asking nodes to look for RDM devices again.
pub fn tod_flush(address: PortAddress) -> Vec<u8> {
    let mut packet = about_rdm(0x8200, address);
    packet[22] = 1;
    packet
}

/// ArtRdm, carrying a message.
pub fn rdm(address: PortAddress, message: &[u8]) -> Vec<u8> {
    let mut packet = about_rdm(0x8300, address);
    // The version of the standard.
    packet[12] = 1;
    // Without the start code.
    packet.extend_from_slice(&message[1..]);
    packet
}

/// What a node says about RDM.
pub fn parse_rdm(packet: &[u8]) -> Option<FromNode> {
    if packet.len() < 24 || &packet[..8] != b"Art-Net\0" {
        return None;
    }
    let address = u16::from_be_bytes([packet[21], packet[23]]);
    match u16::from_le_bytes([packet[8], packet[9]]) {
        // ArtTodData, unless it says that there is none.
        0x8100 if packet[22] == 0 => {
            let count = usize::from(*packet.get(27)?);
            let uids = packet.get(28..28 + count * 6)?.as_chunks().0;
            let uids = uids.iter().map(|uid| Uid::from_bytes(*uid));
            Some(FromNode::Devices {
                address: PortAddress::new(address)?,
                uids: uids.filter(|uid| !uid.is_broadcast()).collect(),
            })
        }
        0x8300 => {
            let mut message = vec![START_CODE];
            message.extend_from_slice(&packet[24..]);
            Some(FromNode::Answer(message))
        }
        _ => None,
    }
}

/// What is in an ArtTimeCode packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtTimecode {
    /// Tells apart what is from the same sender.
    pub stream: u8,
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    /// 24, 25, 29.97 (drop-frame) or 30 frames per second, from 0 to 3.
    pub rate: u8,
}

pub fn parse_timecode(packet: &[u8]) -> Option<ArtTimecode> {
    if packet.len() < 19 || &packet[..10] != b"Art-Net\0\x00\x97" || packet[18] > 3 {
        return None;
    }
    Some(ArtTimecode {
        stream: packet[13],
        frames: packet[14],
        seconds: packet[15],
        minutes: packet[16],
        hours: packet[17],
        rate: packet[18],
    })
}

/// What is used of an ArtPollReply.
#[derive(Debug, PartialEq, Eq)]
pub struct PollReply {
    pub ip: Ipv4Addr,
    pub short_name: String,
    pub long_name: String,
    /// The universes the node outputs.
    pub outputs: Vec<PortAddress>,
    /// Tells apart the replies of a node with more than four ports.
    pub bind_index: u8,
}

pub fn parse_poll_reply(packet: &[u8]) -> Option<PollReply> {
    // Older nodes send shorter replies.
    if packet.len() < 194 || &packet[..10] != b"Art-Net\0\x00\x21" {
        return None;
    }
    let text = |range: std::ops::Range<usize>| {
        let bytes = &packet[range];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
    };
    let base = u16::from(packet[18] & 0x7f) << 8 | u16::from(packet[19] & 0x0f) << 4;
    let outputs = (0..usize::from(packet[173]).min(4))
        .filter(|port| packet[174 + port] & 0x80 != 0)
        .map(|port| PortAddress(base | u16::from(packet[190 + port] & 0x0f)));
    Some(PollReply {
        ip: Ipv4Addr::new(packet[10], packet[11], packet[12], packet[13]),
        short_name: text(26..44),
        long_name: text(44..108),
        outputs: outputs.collect(),
        bind_index: packet.get(211).copied().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the specification of Art-Net 4 lays them out.
    #[test]
    fn packets_about_rdm_are_laid_out_as_in_the_specification() {
        let address = PortAddress(0x1234);
        let request = tod_request(address);
        assert_eq!(request[..12], *b"Art-Net\0\x00\x80\x00\x0e");
        assert_eq!(request[21..25], [0x12, 0, 1, 0x34]);
        let flush = tod_flush(address);
        assert_eq!(flush[8..12], [0x00, 0x82, 0, 14]);
        assert_eq!(flush[21..], [0x12, 1, 0x34]);
        let rdm = rdm(address, &[0xcc, 1, 24]);
        assert_eq!(rdm[8..13], [0x00, 0x83, 0, 14, 1]);
        assert_eq!(rdm[21..], [0x12, 0, 0x34, 1, 24]);
    }

    #[test]
    fn what_nodes_say_about_rdm_is_read() {
        let mut data = vec![0; 28];
        data[..12].copy_from_slice(b"Art-Net\0\x00\x81\x00\x0e");
        data[21..24].copy_from_slice(&[0x12, 0, 0x34]);
        data[27] = 2;
        data.extend([0x41, 0x44, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        let expected = FromNode::Devices {
            address: PortAddress(0x1234),
            uids: vec![Uid::new(0x4144, 1)],
        };
        assert_eq!(parse_rdm(&data), Some(expected));
        for length in 0..data.len() {
            assert_eq!(parse_rdm(&data[..length]), None);
        }
        let mut none = data.clone();
        none[22] = 0xff;
        assert_eq!(parse_rdm(&none), None);
    }
}
