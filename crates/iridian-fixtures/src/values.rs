//! The values of a fixture's attributes.

use std::collections::BTreeSet;

use crate::{
    Attribute, AttributePath, AttributeValue, ChannelSpec, ColorChannel, EmitterKind, RangeValue,
};

/// The value of each attribute, if it has one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttributeValues([Option<AttributeValue>; Attribute::ALL.len()]);

impl AttributeValues {
    pub fn get(&self, attribute: Attribute) -> Option<AttributeValue> {
        self.0[attribute as usize]
    }

    /// Nothing happens if it is another attribute's kind of value.
    pub fn set(&mut self, attribute: Attribute, value: AttributeValue) {
        if value.kind() == attribute.kind() {
            self.0[attribute as usize] = Some(value);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Attribute, AttributeValue)> {
        let values = Attribute::ALL.into_iter().zip(self.0);
        values.filter_map(|(attribute, value)| Some((attribute, value?)))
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
