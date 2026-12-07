//! Art-Net packets.

use std::net::Ipv4Addr;

use iridian_core::Slots;

use super::PortAddress;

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
