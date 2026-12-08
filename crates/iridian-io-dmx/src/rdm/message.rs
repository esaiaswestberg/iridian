//! The messages of RDM, as in ANSI E1.20.

use super::{OURSELVES, Uid};

/// What tells RDM from channels on a DMX line.
pub const START_CODE: u8 = 0xcc;
const SUB_START_CODE: u8 = 1;
/// Of a message without data or checksum.
const HEADER: usize = 24;
/// The most data that a message can have.
pub const MAX_DATA: usize = 231;

/// What messages are about.
pub mod pid {
    pub const DISC_UNIQUE_BRANCH: u16 = 0x0001;
    pub const DISC_MUTE: u16 = 0x0002;
    pub const DISC_UN_MUTE: u16 = 0x0003;
    pub const QUEUED_MESSAGE: u16 = 0x0020;
    pub const STATUS_MESSAGES: u16 = 0x0030;
    pub const STATUS_ID_DESCRIPTION: u16 = 0x0031;
    pub const SUPPORTED_PARAMETERS: u16 = 0x0050;
    pub const DEVICE_INFO: u16 = 0x0060;
    pub const DEVICE_MODEL_DESCRIPTION: u16 = 0x0080;
    pub const MANUFACTURER_LABEL: u16 = 0x0081;
    pub const DEVICE_LABEL: u16 = 0x0082;
    pub const SOFTWARE_VERSION_LABEL: u16 = 0x00c0;
    pub const DMX_PERSONALITY: u16 = 0x00e0;
    pub const DMX_PERSONALITY_DESCRIPTION: u16 = 0x00e1;
    pub const DMX_START_ADDRESS: u16 = 0x00f0;
    pub const SENSOR_DEFINITION: u16 = 0x0200;
    pub const SENSOR_VALUE: u16 = 0x0201;
    pub const DEVICE_HOURS: u16 = 0x0400;
    pub const LAMP_HOURS: u16 = 0x0401;
    pub const IDENTIFY_DEVICE: u16 = 0x1000;
}

/// What a request wants. Answers have the next number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Class {
    Discovery = 0x10,
    Get = 0x20,
    Set = 0x30,
}

/// A question or an instruction for a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub to: Uid,
    /// Tells answers to this from those to earlier ones.
    pub transaction: u8,
    pub class: Class,
    pub pid: u16,
    pub data: Vec<u8>,
}

impl Request {
    pub fn bytes(&self) -> Vec<u8> {
        let message = Message {
            to: self.to,
            from: *OURSELVES,
            transaction: self.transaction,
            // In a request, this is the number of the port.
            kind: 1,
            queued: 0,
            sub_device: 0,
            class: self.class as u8,
            pid: self.pid,
            data: self.data.clone(),
        };
        message.bytes()
    }

    /// The message in some bytes, if it is the answer.
    pub fn answer(&self, bytes: &[u8]) -> Option<Message> {
        let message = Message::parse(bytes)?;
        let ours = message.to == *OURSELVES
            && message.from == self.to
            && message.transaction == self.transaction
            && message.sub_device == 0;
        let about_this = match self.pid {
            // The answer is one to an earlier request.
            pid::QUEUED_MESSAGE => [0x21, 0x31].contains(&message.class),
            _ => message.class == self.class as u8 + 1 && message.pid == self.pid,
        };
        (ours && about_this).then_some(message)
    }
}

/// Any message, such as an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub to: Uid,
    pub from: Uid,
    pub transaction: u8,
    pub kind: u8,
    /// How many messages the device has waiting.
    pub queued: u8,
    pub sub_device: u16,
    pub class: u8,
    pub pid: u16,
    pub data: Vec<u8>,
}

/// The kinds of answers.
pub const ACK: u8 = 0;
/// The device needs more time, in tenths of a second.
pub const ACK_TIMER: u8 = 1;
/// The device will not do it, for a reason.
pub const NACK: u8 = 2;
/// There is more. The same request gets the rest.
pub const ACK_OVERFLOW: u8 = 3;

impl Message {
    /// With the start code and the checksum.
    pub fn bytes(&self) -> Vec<u8> {
        let data = &self.data[..self.data.len().min(MAX_DATA)];
        let mut bytes = vec![START_CODE, SUB_START_CODE, (HEADER + data.len()) as u8];
        bytes.extend(self.to.bytes());
        bytes.extend(self.from.bytes());
        bytes.extend([self.transaction, self.kind, self.queued]);
        bytes.extend(self.sub_device.to_be_bytes());
        bytes.push(self.class);
        bytes.extend(self.pid.to_be_bytes());
        bytes.push(data.len() as u8);
        bytes.extend(data);
        bytes.extend(sum(&bytes).to_be_bytes());
        bytes
    }

    /// Reads a message, if it is not damaged. There may be something after it.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let length = usize::from(*bytes.get(2)?);
        if bytes[..2] != [START_CODE, SUB_START_CODE] || length < HEADER {
            return None;
        }
        let (message, checksum) = (bytes.get(..length)?, bytes.get(length..length + 2)?);
        let word = |i: usize| u16::from_be_bytes([message[i], message[i + 1]]);
        let uid = |i: usize| Uid::from_bytes(std::array::from_fn(|k| message[i + k]));
        if checksum != sum(message).to_be_bytes() || usize::from(message[23]) != length - HEADER {
            return None;
        }
        Some(Self {
            to: uid(3),
            from: uid(9),
            transaction: message[15],
            kind: message[16],
            queued: message[17],
            sub_device: word(18),
            class: message[20],
            pid: word(21),
            data: message[HEADER..].to_vec(),
        })
    }
}

fn sum(bytes: &[u8]) -> u16 {
    let bytes = bytes.iter().map(|byte| u16::from(*byte));
    bytes.fold(0, u16::wrapping_add)
}

/// How a device answers when it is called. Each byte is sent as two, so that it shows if several
/// devices answer at once.
pub fn found(uid: Uid) -> Vec<u8> {
    let encode = |bytes: &[u8]| -> Vec<u8> {
        let pairs = bytes.iter().flat_map(|byte| [byte | 0xaa, byte | 0x55]);
        pairs.collect()
    };
    let mut bytes = vec![0xfe; 7];
    bytes.push(0xaa);
    let uid = encode(&uid.bytes());
    let checksum = encode(&sum(&uid).to_be_bytes());
    bytes.extend(uid);
    bytes.extend(checksum);
    bytes
}

/// Reads that, if it is one device and nothing got lost.
pub fn parse_found(bytes: &[u8]) -> Option<Uid> {
    // Some or all of those before may be missing.
    let start = bytes.iter().position(|byte| *byte == 0xaa)?;
    if start > 7 || bytes[..start].iter().any(|byte| *byte != 0xfe) {
        return None;
    }
    let encoded = bytes.get(start + 1..start + 17)?;
    let decode = |i: usize| encoded[i * 2] & encoded[i * 2 + 1];
    let checksum = u16::from_be_bytes([decode(6), decode(7)]);
    let uid = Uid::from_bytes(std::array::from_fn(decode));
    (checksum == sum(&encoded[..12]) && !uid.is_broadcast()).then_some(uid)
}

/// Why a device refused.
pub fn refusal(reason: u16) -> String {
    let text = match reason {
        0x0000 => "it does not know this",
        0x0001 => "the request is malformed",
        0x0002 => "something in it is broken",
        0x0003 => "its proxy will not do this",
        0x0004 => "it is write-protected",
        0x0005 => "it cannot do this",
        0x0006 => "the value is out of range",
        0x0007 => "its buffer is full",
        0x0008 => "the message is too long",
        0x0009 => "it has no such sub-device",
        0x000a => "its proxy's buffer is full",
        _ => return format!("reason {reason:#06x}"),
    };
    text.into()
}

/// Text, which devices may fill up with zeros.
pub fn text(data: &[u8]) -> String {
    let end = data.iter().position(|byte| *byte == 0);
    let text = String::from_utf8_lossy(&data[..end.unwrap_or(data.len())]);
    let shown: String = text.chars().filter(|c| !c.is_control()).collect();
    shown.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        Request {
            to: Uid::new(0x1234, 0x5678_9abc),
            transaction: 7,
            class: Class::Get,
            pid: pid::DEVICE_LABEL,
            data: vec![],
        }
    }

    fn answer() -> Message {
        Message {
            to: *OURSELVES,
            from: request().to,
            transaction: 7,
            kind: ACK,
            queued: 0,
            sub_device: 0,
            class: 0x21,
            pid: pid::DEVICE_LABEL,
            data: b"Left".to_vec(),
        }
    }

    #[test]
    fn a_request_is_laid_out_as_in_the_standard() {
        let bytes = request().bytes();
        assert_eq!(bytes[..3], [0xcc, 0x01, 24]);
        assert_eq!(bytes[3..9], [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]);
        assert_eq!(bytes[9..11], [0x7f, 0xf0]);
        assert_eq!(bytes[15..24], [7, 1, 0, 0, 0, 0x20, 0x00, 0x82, 0]);
        let sum: u32 = bytes[..24].iter().map(|byte| u32::from(*byte)).sum();
        assert_eq!(bytes[24..], (sum as u16).to_be_bytes());
    }

    #[test]
    fn only_the_answer_to_a_request_counts() {
        assert_eq!(request().answer(&answer().bytes()), Some(answer()));
        let other = |change: fn(&mut Message)| {
            let mut message = answer();
            change(&mut message);
            request().answer(&message.bytes())
        };
        assert_eq!(other(|m| m.transaction = 6), None, "late");
        assert_eq!(other(|m| m.from = Uid::new(1, 1)), None);
        assert_eq!(other(|m| m.to = Uid::new(1, 1)), None);
        assert_eq!(other(|m| m.pid = pid::DEVICE_INFO), None);
        assert_eq!(other(|m| m.class = 0x31), None);
    }

    #[test]
    fn damage_shows() {
        let bytes = answer().bytes();
        for i in 0..bytes.len() {
            assert_eq!(Message::parse(&bytes[..i]), None);
            let mut damaged = bytes.clone();
            damaged[i] ^= 0x10;
            assert_eq!(Message::parse(&damaged), None, "byte {i}");
        }
        assert_eq!(Message::parse(&[0xcc, 1, 255]), None);
    }

    #[test]
    fn a_device_is_found_unless_several_answer() {
        let (a, b) = (Uid::new(0x4144, 1), Uid::new(0x4144, 2));
        let bytes = found(a);
        assert_eq!(bytes.len(), 24);
        assert_eq!(parse_found(&bytes), Some(a));
        assert_eq!(parse_found(&bytes[7..]), Some(a), "without what is before");
        assert_eq!(parse_found(&bytes[..23]), None);
        assert_eq!(parse_found(&[]), None);
        let both: Vec<_> = bytes.iter().zip(found(b)).map(|(x, y)| x | y).collect();
        assert_eq!(parse_found(&both), None);
    }

    #[test]
    fn text_is_cleaned_up() {
        assert_eq!(text(b"Spot\0\xff\xff"), "Spot");
        assert_eq!(text(b" A\x1b\nB "), "AB");
    }
}
