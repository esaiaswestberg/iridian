//! Makes colours by filtering white light: with CMY, colour wheels, and CTO and CTB.

use super::{
    NEUTRAL,
    output::{Output, Ranged},
};
use crate::{ChannelSpec, Color, FixtureDefinition, RangeValue};

/// A colour wheel.
#[derive(Clone, Debug, PartialEq)]
pub struct Wheel {
    channel: Ranged,
    /// The slots that can be selected.
    slots: Vec<(String, Color)>,
    open: Option<String>,
}

impl Wheel {
    pub fn new(output: Output, channel: &ChannelSpec, definition: &FixtureDefinition) -> Self {
        let ranged = Ranged::new(output, channel);
        let wheel = channel.wheel.as_ref();
        let slots = wheel.and_then(|name| definition.wheels.get(name));
        let slots = slots.into_iter().flatten().filter(|s| ranged.has(&s.name));
        let mut known = Vec::new();
        let mut open = None;
        for slot in slots {
            match slot.color {
                Some(color) => known.push((slot.name.clone(), Color::from_srgb(color.0))),
                // Others may be rainbows and the like.
                None if open.is_none() => open = Some(slot.name.clone()),
                None => {}
            }
        }
        if let Some(open) = &open {
            known.push((open.clone(), Color::WHITE));
        } else {
            let white = known.iter().find(|(_, color)| *color == Color::WHITE);
            open = white.map(|(name, _)| name.clone());
        }
        Self {
            channel: ranged,
            slots: known,
            open,
        }
    }

    pub fn has_default(&self) -> bool {
        self.channel.has_default
    }

    pub fn set_open(&self, slots: &mut [u8]) {
        if let Some(open) = &self.open {
            self.channel.set_name(slots, open);
        }
    }

    /// Selects the slot that looks the most like a colour.
    pub fn set(&self, slots: &mut [u8], color: &Color) {
        match self.find(color) {
            Some((name, _)) => self.channel.set_name(slots, name),
            None => self.set_open(slots),
        }
    }

    /// Its channel.
    pub fn output(&self) -> &Output {
        &self.channel.output
    }

    /// The colour that is selected, as far as it is known.
    pub fn get(&self, slots: &[u8]) -> Color {
        let name = self.channel.name_at(slots[self.output().index()]);
        let slot = self.slots.iter().find(|(n, _)| Some(&**n) == name);
        slot.map_or(Color::WHITE, |(_, color)| *color)
    }

    /// The colour of the slot that looks the most like a colour.
    pub fn nearest(&self, color: &Color) -> Option<Color> {
        self.find(color).map(|(_, color)| *color)
    }

    fn find(&self, color: &Color) -> Option<&(String, Color)> {
        // How bright it is does not matter, as a filter cannot change that.
        let max = color.max();
        if max <= 0.0 {
            return None;
        }
        let wanted = Color::new(color.rgb.map(|part| part / max));
        let distance = |(_, slot): &&(String, Color)| wanted.difference(slot);
        let by_distance = |a: &&_, b: &&_| distance(a).total_cmp(&distance(b));
        self.slots.iter().min_by(by_distance)
    }
}

/// A channel that makes white light warmer or cooler.
#[derive(Clone, Debug, PartialEq)]
pub struct Temperature {
    output: Output,
    /// What its values mean: the first and the last, and how warm the light is at each, in kelvin.
    spans: Vec<([u8; 2], [f32; 2])>,
    pub has_default: bool,
}

/// Without a filter, and with all of one, if the definition does not say.
pub const CTO: [f32; 2] = [6500.0, 3200.0];
pub const CTB: [f32; 2] = [6500.0, 10_000.0];

impl Temperature {
    pub fn new(output: Output, channel: &ChannelSpec, default: [f32; 2]) -> Self {
        let spans = channel.ranges.iter().filter_map(|range| {
            let kelvin = match range.value.as_ref()? {
                RangeValue::Span(span) => span.map(|kelvin| kelvin as f32),
                RangeValue::Number(kelvin) => [*kelvin as f32; 2],
                RangeValue::Name(_) => return None,
            };
            let valid = kelvin.iter().all(|kelvin| *kelvin > 0.0);
            valid.then_some((range.range, kelvin))
        });
        let mut spans: Vec<_> = spans.collect();
        if spans.is_empty() {
            spans.push(([0, 255], default));
        }
        Self {
            output,
            spans,
            has_default: channel.default.is_some(),
        }
    }

    /// Its channel.
    pub fn output(&self) -> &Output {
        &self.output
    }

    /// How warm it makes white light, in kelvin.
    pub fn get(&self, slots: &[u8]) -> f32 {
        let value = slots[self.output.index()];
        let distance = |[first, last]: &[u8; 2]| value.clamp(*first, *last).abs_diff(value);
        let span = self.spans.iter().min_by_key(|(range, _)| distance(range));
        let Some(([first, last], [from, to])) = span else {
            return NEUTRAL;
        };
        let position = match last - first {
            0 => 0.0,
            length => f32::from(value.clamp(*first, *last) - first) / f32::from(length),
        };
        // As in `set`.
        1e6 / (1e6 / from + (1e6 / to - 1e6 / from) * position)
    }

    /// Comes as close as it can.
    pub fn set(&self, slots: &mut [u8], kelvin: f32) {
        // Equal steps of this look about the same, and filters are made accordingly.
        let mired = |kelvin: f32| 1e6 / kelvin;
        let wanted = mired(kelvin);
        let closest = self.spans.iter().map(|(range, span)| {
            let [from, to] = span.map(mired);
            let position = if from == to {
                0.0
            } else {
                ((wanted - from) / (to - from)).clamp(0.0, 1.0)
            };
            let difference = (from + (to - from) * position - wanted).abs();
            (difference, range, position)
        });
        if let Some((_, range, position)) = closest.min_by(|a, b| a.0.total_cmp(&b.0)) {
            self.output.set_within(slots, *range, position);
        }
    }
}
