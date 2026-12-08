//! Channels, as something to set to a value.

use crate::{ChannelRange, ChannelSpec, RangeValue, definition::range_names};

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

    /// The position of the channel, or the first of them.
    pub fn index(&self) -> usize {
        self.coarse
    }

    /// Whether something is true of any of its channels.
    pub fn any(&self, is: impl Fn(usize) -> bool) -> bool {
        is(self.coarse) || self.fine.is_some_and(is)
    }

    /// Its value, from 0 to 1.
    pub fn get(&self, slots: &[u8]) -> f32 {
        match self.fine {
            None => f32::from(slots[self.coarse]) / 255.0,
            Some(fine) => {
                let value = u16::from_be_bytes([slots[self.coarse], slots[fine]]);
                f32::from(value) / 65535.0
            }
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
        range_names(&self.ranges)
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
        if let Some((range, position)) = self.find(number, usual) {
            self.output.set_within(slots, range, position);
        }
    }

    /// The ranges that stand for numbers.
    fn spans(&self) -> impl Iterator<Item = Span> {
        let spans = self.ranges.iter();
        spans.filter_map(|range| match *range.value.as_ref()? {
            RangeValue::Number(number) => Some((range.range, [number as f32; 2])),
            RangeValue::Span(span) => Some((range.range, span.map(|end| end as f32))),
            RangeValue::Name(_) => None,
        })
    }

    fn find(&self, number: f32, usual: Span) -> Option<([u8; 2], f32)> {
        closest(self.spans(), number).or_else(|| closest([usual].into_iter(), number))
    }

    /// The number that `set_number` actually sets it to.
    pub fn nearest(&self, number: f32, usual: Span) -> f32 {
        let Some((range, position)) = self.find(number, usual) else {
            return number;
        };
        let found = self.spans().find(|(other, _)| *other == range);
        let (_, [from, to]) = found.unwrap_or(usual);
        from + (to - from) * position
    }

    /// The number that a value stands for, or the closest one that any does.
    pub fn number_at(&self, value: u8, usual: Span) -> f32 {
        let spans = match self.has_numbers() {
            true => self.spans().collect(),
            false => vec![usual],
        };
        let numbers = spans.into_iter().map(|([first, last], [from, to])| {
            let inside = value.clamp(first, last);
            let position = match last - first {
                0 => 0.0,
                length => f32::from(inside - first) / f32::from(length),
            };
            (inside.abs_diff(value), from + (to - from) * position)
        });
        let closest = numbers.min_by_key(|(distance, _)| *distance);
        closest.map_or(0.0, |(_, number)| number)
    }

    /// The number that it is set to.
    pub fn get(&self, slots: &[u8], usual: Span) -> f32 {
        if !self.has_numbers() && usual.0 == [0, 255] {
            // With its fine channel.
            let [from, to] = usual.1;
            return from + (to - from) * self.output.get(slots);
        }
        self.number_at(slots[self.output.index()], usual)
    }

    /// Whether a value stands for a number.
    pub fn is_number(&self, value: u8, usual: Span) -> bool {
        let contains = |[first, last]: [u8; 2]| (first..=last).contains(&value);
        match self.is_described() {
            true => self.spans().any(|(range, _)| contains(range)),
            false => contains(usual.0),
        }
    }

    /// The name of what a value stands for, if it has one.
    pub fn name_at(&self, value: u8) -> Option<&str> {
        let mut ranges = self.ranges.iter();
        let range = ranges.find(|r| (r.range[0]..=r.range[1]).contains(&value))?;
        match range.value.as_ref()? {
            RangeValue::Name(name) => Some(name),
            _ => None,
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
