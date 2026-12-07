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

    /// The names of its ranges, without repeats. Values refer to them by their position.
    pub fn names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        for range in &self.ranges {
            if let Some(RangeValue::Name(name)) = &range.value
                && !names.contains(&name.as_str())
            {
                names.push(name.as_str());
            }
        }
        names
    }

    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a ChannelRange> {
        let is = move |range: &&ChannelRange| matches!(&range.value, Some(RangeValue::Name(n)) if n == name);
        self.ranges.iter().filter(is)
    }

    pub fn has(&self, name: &str) -> bool {
        self.named(name).next().is_some()
    }

    /// How long a range has to be held, in seconds.
    pub fn hold(&self, name: &str) -> Option<f64> {
        self.named(name).find_map(|range| range.hold)
    }

    /// Sets it to the middle of the range with a name, if there is one.
    pub fn set_name(&self, slots: &mut [u8], name: &str) {
        let still = self.named(name).find(|range| range.shake.is_none());
        if let Some(range) = still.or_else(|| self.named(name).next()) {
            let [first, last] = range.range;
            let middle = first + (last - first) / 2;
            self.output.set_within(slots, [middle; 2], 0.0);
        }
    }

    /// Like `set_name`, but shaking at a speed from 0 to 1, if it can.
    pub fn set_name_shaking(&self, slots: &mut [u8], name: &str, speed: f32) {
        let shaking = self.named(name).filter_map(|range| {
            let span = range.shake?.map(|speed| speed as f32);
            Some((range.range, span))
        });
        match closest(shaking, speed) {
            Some((range, position)) => self.output.set_within(slots, range, position),
            None => self.set_name(slots, name),
        }
    }

    /// Sets it to where its value is closest to a number. `usual` is what the channel means if the
    /// definition does not say.
    pub fn set_number(&self, slots: &mut [u8], number: f32, usual: Span) {
        let spans = self
            .ranges
            .iter()
            .filter_map(|range| match *range.value.as_ref()? {
                RangeValue::Number(number) => Some((range.range, [number as f32; 2])),
                RangeValue::Span(span) => Some((range.range, span.map(|end| end as f32))),
                RangeValue::Name(_) => None,
            });
        let found = closest(spans, number).or_else(|| closest([usual].into_iter(), number));
        if let Some((range, position)) = found {
            self.output.set_within(slots, range, position);
        }
    }

    pub fn has_numbers(&self) -> bool {
        let number = |range: &ChannelRange| {
            matches!(
                range.value,
                Some(RangeValue::Number(_) | RangeValue::Span(_))
            )
        };
        self.ranges.iter().any(number)
    }

    /// Whether any of its ranges have names or numbers.
    pub fn is_described(&self) -> bool {
        self.ranges.iter().any(|range| range.value.is_some())
    }
}

/// The first and the last value of a range, and what they stand for.
pub type Span = ([u8; 2], [f32; 2]);

/// The range where a number is closest to being, and its position in it, from 0 to 1.
fn closest(spans: impl Iterator<Item = Span>, number: f32) -> Option<([u8; 2], f32)> {
    let options = spans.map(|(range, [from, to])| {
        let position = if from == to {
            0.0
        } else {
            ((number - from) / (to - from)).clamp(0.0, 1.0)
        };
        let difference = (from + (to - from) * position - number).abs();
        (difference, range, position)
    });
    let best = options.min_by(|a, b| a.0.total_cmp(&b.0));
    best.map(|(_, range, position)| (range, position))
}
