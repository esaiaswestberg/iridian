use std::{fmt, str::FromStr};

/// Identifies an RDM device. Every one in the world has another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uid(u64);

impl Uid {
    /// Every device.
    pub const ALL: Self = Self(0xffff_ffff_ffff);
    /// The lowest and the highest that a device can have.
    pub const FIRST: Self = Self(0);
    pub const LAST: Self = Self(0xffff_ffff_fffe);

    pub const fn new(manufacturer: u16, device: u32) -> Self {
        Self((manufacturer as u64) << 32 | device as u64)
    }

    pub fn manufacturer(self) -> u16 {
        (self.0 >> 32) as u16
    }

    /// Whether it stands for several devices.
    pub fn is_broadcast(self) -> bool {
        self.0 & 0xffff_ffff == 0xffff_ffff
    }

    pub fn bytes(self) -> [u8; 6] {
        let [_, _, bytes @ ..] = self.0.to_be_bytes();
        bytes
    }

    pub fn from_bytes([a, b, c, d, e, f]: [u8; 6]) -> Self {
        Self(u64::from_be_bytes([0, 0, a, b, c, d, e, f]))
    }

    /// Of those from here to another: the last of the lower half, and the first of the upper one.
    pub(super) fn halves(self, last: Self) -> (Self, Self) {
        let middle = self.0 + (last.0 - self.0) / 2;
        (Self(middle), Self(middle + 1))
    }
}

/// As it is usually written, such as `4144:00000001`.
impl fmt::Display for Uid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04x}:{:08x}", self.manufacturer(), self.0 as u32)
    }
}

impl FromStr for Uid {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let hex = |digits: &str, length| {
            let valid = digits.len() == length && digits.bytes().all(|b| b.is_ascii_hexdigit());
            valid
                .then(|| u32::from_str_radix(digits, 16).ok())
                .flatten()
        };
        let parse = || {
            let (manufacturer, device) = text.split_once(':')?;
            Some(Self::new(hex(manufacturer, 4)? as u16, hex(device, 8)?))
        };
        parse().ok_or_else(|| format!("'{text}' is not the id of an RDM device"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_written_as_usual() {
        let uid = Uid::new(0x4144, 0xabc);
        assert_eq!(uid.to_string(), "4144:00000abc");
        assert_eq!("4144:00000abc".parse(), Ok(uid));
        assert_eq!(uid.bytes(), [0x41, 0x44, 0, 0, 0x0a, 0xbc]);
        assert_eq!(Uid::from_bytes(uid.bytes()), uid);
        for wrong in ["", "4144", "4144:abc", "4144:+0000abc", "zzzz:00000001"] {
            wrong.parse::<Uid>().unwrap_err();
        }
    }
}
