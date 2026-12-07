//! Channels, as something to set to a value.

use crate::{ChannelRange, ChannelSpec, RangeValue};

/// A channel, or two that make up a 16-bit one. They are indices into the fixture's channels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    coarse: usize,
    fine: Option<usize>,
}

impl Output {
    pub fn new(index: usize, channels: &[ChannelSpec]) -> Self {
        let fine = channels[index].fine.as_ref();
        Self {
            coarse: index,
            fine: fine.and_then(|name| channels.iter().position(|c| c.name == *name)),
        }
    }

    /// Sets it to a value from 0 to 1.
    pub fn set(&self, slots: &mut [u8], value: f32) {
        self.set_within(slots, [0, 255], value);
    }

    /// Sets it to a value from 0 to 1, between the first and the last value of a range.
    pub fn set_within(&self, slots: &mut [u8], [first, last]: [u8; 2], value: f32) {
        let value = f64::from(value.clamp(0.0, 1.0));
        let (first, last) = (f64::from(first), f64::from(last));
        // `as` clamps.
        match self.fine {
            None => slots[self.coarse] = (first + (last - first) * value).round() as u8,
            Some(fine) => {
                // The last value ends where the next one starts.
                let (first, last) = (first * 256.0, last * 256.0 + 255.0);
                let [high, low] = ((first + (last - first) * value).round() as u16).to_be_bytes();
                slots[self.coarse] = high;
                slots[fine] = low;
            }
        }
    }

    pub fn default(&self, defaults: &[u8]) -> u8 {
        defaults[self.coarse]
    }
}

/// A channel whose values mean different things.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranged {
    pub output: Output,
    pub ranges: Vec<ChannelRange>,
    /// Whether the definition says what to do if nothing sets it.
    pub has_default: bool,
}

impl Ranged {
    pub fn new(output: Output, channel: &ChannelSpec) -> Self {
        Self {
            output,
            ranges: channel.ranges.clone(),
            has_default: channel.default.is_some(),
        }
    }

    fn find(&self, name: &str) -> Option<&ChannelRange> {
        let is =
            |range: &&ChannelRange| matches!(&range.value, Some(RangeValue::Name(n)) if n == name);
        self.ranges.iter().find(is)
    }

    pub fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// Sets it to the middle of the range with a name, if there is one.
    pub fn set_name(&self, slots: &mut [u8], name: &str) {
        if let Some(range) = self.find(name) {
            let [first, last] = range.range;
            let middle = first + (last - first) / 2;
            self.output.set_within(slots, [middle; 2], 0.0);
        }
    }
}
