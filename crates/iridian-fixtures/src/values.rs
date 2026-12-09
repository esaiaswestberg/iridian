//! The values of a fixture's attributes.

use std::{collections::BTreeSet, fmt};

use crate::{
    Attribute, AttributeKind, AttributePath, AttributeValue, ChannelSpec, Color, ColorChannel,
    EmitterKind, RangeValue, Slot, Strobe,
};

const COUNT: usize = Attribute::ALL.len();

/// The value of each attribute, if it has one.
///
/// The engine goes through those of all fixtures in every frame, so this is a lot smaller than an array
/// of `Option<AttributeValue>`, and all that it takes to clear it is `set`.
#[derive(Clone)]
pub struct AttributeValues {
    /// Those that have a value, as bits.
    set: u16,
    color: Color,
    /// What else there is, by attribute. What it means depends on the kind.
    numbers: [f32; COUNT],
    indices: [u16; COUNT],
}

// What `indices` is for a strobe.
const OPEN: u16 = 0;
const CLOSED: u16 = 1;
const HERTZ: u16 = 2;

impl Default for AttributeValues {
    fn default() -> Self {
        Self {
            set: 0,
            color: Color::BLACK,
            numbers: [0.0; COUNT],
            indices: [0; COUNT],
        }
    }
}

impl PartialEq for AttributeValues {
    fn eq(&self, other: &Self) -> bool {
        // What is left of values that were cleared does not count.
        self.set == other.set && self.iter().eq(other.iter())
    }
}

impl fmt::Debug for AttributeValues {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl AttributeValues {
    pub fn get(&self, attribute: Attribute) -> Option<AttributeValue> {
        let i = attribute as usize;
        if self.set & 1 << i == 0 {
            return None;
        }
        let (number, index) = (self.numbers[i], self.indices[i]);
        Some(match attribute.kind() {
            AttributeKind::Scalar => AttributeValue::Scalar(number),
            AttributeKind::Angle => AttributeValue::Angle(number),
            AttributeKind::Color => AttributeValue::Color(self.color),
            AttributeKind::Strobe => AttributeValue::Strobe(match index {
                OPEN => Strobe::Open,
                CLOSED => Strobe::Closed,
                _ => Strobe::Hertz(number),
            }),
            AttributeKind::Slot => AttributeValue::Slot(Slot {
                index,
                shake: (!number.is_nan()).then_some(number),
            }),
            AttributeKind::Action => AttributeValue::Action((number > 0.0).then_some(index)),
        })
    }

    /// Nothing happens if it is another attribute's kind of value.
    pub fn set(&mut self, attribute: Attribute, value: AttributeValue) {
        if value.kind() != attribute.kind() {
            return;
        }
        let i = attribute as usize;
        self.set |= 1 << i;
        (self.numbers[i], self.indices[i]) = match value {
            AttributeValue::Scalar(number) | AttributeValue::Angle(number) => (number, 0),
            AttributeValue::Color(color) => {
                self.color = color;
                return;
            }
            AttributeValue::Strobe(Strobe::Open) => (0.0, OPEN),
            AttributeValue::Strobe(Strobe::Closed) => (0.0, CLOSED),
            AttributeValue::Strobe(Strobe::Hertz(hertz)) => (hertz, HERTZ),
            AttributeValue::Slot(Slot { index, shake }) => (shake.unwrap_or(f32::NAN), index),
            AttributeValue::Action(None) => (0.0, 0),
            AttributeValue::Action(Some(index)) => (1.0, index),
        };
    }

    /// Has no attribute have a value.
    pub fn clear(&mut self) {
        self.set = 0;
    }

    pub fn iter(&self) -> impl Iterator<Item = (Attribute, AttributeValue)> {
        let all = Attribute::ALL.into_iter();
        all.filter_map(|attribute| Some((attribute, self.get(attribute)?)))
    }
}

/// The attributes of a cell of a fixture with these channels, or of what belongs to no cell.
pub fn attributes(channels: &[ChannelSpec], cell: Option<usize>) -> BTreeSet<Attribute> {
    let channels = || channels.iter().filter(|channel| channel.cell == cell);
    let paths = channels().filter_map(|channel| channel.attribute);
    let mut attributes: BTreeSet<_> = paths.map(AttributePath::attribute).collect();
    if channels().any(can_dim) {
        attributes.insert(Attribute::Dimmer);
    }
    attributes
}

/// Whether a channel can stand in for a dimmer.
fn can_dim(channel: &ChannelSpec) -> bool {
    match channel.attribute {
        Some(AttributePath::Color(ColorChannel::Emitter(emitter))) => emitter != EmitterKind::Uv,
        Some(AttributePath::Strobe) => {
            let closed = RangeValue::Name("closed".into());
            channel
                .ranges
                .iter()
                .any(|r| r.value.as_ref() == Some(&closed))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_can_be_read_back() {
        let slot = |index, shake| AttributeValue::Slot(Slot { index, shake });
        let mut color = Color::WHITE;
        color.emitters.set(EmitterKind::Uv, 0.0);
        for (attribute, value) in [
            (Attribute::Dimmer, AttributeValue::Scalar(0.25)),
            (Attribute::Pan, AttributeValue::Angle(-90.0)),
            (Attribute::Color, AttributeValue::Color(color)),
            (Attribute::Strobe, AttributeValue::Strobe(Strobe::Open)),
            (Attribute::Strobe, AttributeValue::Strobe(Strobe::Closed)),
            (
                Attribute::Strobe,
                AttributeValue::Strobe(Strobe::Hertz(0.0)),
            ),
            (Attribute::Gobo, slot(3, None)),
            (Attribute::Prism, slot(u16::MAX, Some(0.0))),
            (Attribute::Control, AttributeValue::Action(None)),
            (Attribute::Control, AttributeValue::Action(Some(0))),
        ] {
            let mut values = AttributeValues::default();
            values.set(attribute, value);
            assert_eq!(values.get(attribute), Some(value));
            assert_eq!(values.iter().count(), 1);
            values.clear();
            assert_eq!(values, AttributeValues::default());
        }
        let mut values = AttributeValues::default();
        values.set(Attribute::Pan, AttributeValue::Scalar(1.0));
        assert_eq!(values.get(Attribute::Pan), None);
    }
}
