//! Turns the values of attributes into those of channels. See docs/architecture/fixture-model.md.

mod additive;
mod output;
mod solve;
#[cfg(test)]
mod tests;

use crate::{
    Attribute, AttributePath, AttributeValue, AttributeValues, ChannelSpec, Color, ColorChannel,
    EmitterKind, FixtureDefinition, Strobe,
};
use additive::Additive;
pub use additive::WhiteStrategy;
use output::{Output, Ranged};
use serde::{Deserialize, Serialize};

/// What the code can choose about a fixture's channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapperOptions {
    pub white: WhiteStrategy,
}

/// How a fixture's attributes set its channels. This is worked out once, when the code loads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mapper {
    /// The value of each channel if nothing sets it.
    defaults: Vec<u8>,
    dimmers: Vec<Output>,
    emitters: Vec<(EmitterKind, Output)>,
    /// How colours are mixed from the emitters.
    additive: Option<Additive>,
    shutters: Vec<Ranged>,
    /// What dims the fixture.
    dimming: Dimming,
}

/// What an attribute called `dimmer` controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Dimming {
    /// Channels for just that.
    #[default]
    Channels,
    /// The emitters, as there is no such channel.
    Emitters,
    /// The shutter, as there is nothing else: it is either open or closed.
    Shutter,
}

impl Mapper {
    /// The channels must be those of one of the definition's modes.
    pub fn new(
        definition: &FixtureDefinition,
        channels: &[ChannelSpec],
        options: MapperOptions,
    ) -> Self {
        let mut mapper = Self {
            defaults: channels.iter().map(|c| c.default.unwrap_or(0)).collect(),
            ..Self::default()
        };
        for (i, channel) in channels.iter().enumerate() {
            let output = Output::new(i, channels);
            match channel.attribute {
                Some(AttributePath::Dimmer) => mapper.dimmers.push(output),
                Some(AttributePath::Color(ColorChannel::Emitter(emitter))) => {
                    mapper.emitters.push((emitter, output));
                }
                Some(AttributePath::Strobe) => {
                    mapper.shutters.push(Ranged::new(output, channel));
                }
                _ => {}
            }
        }
        if !mapper.emitters.is_empty() {
            let kinds = mapper.emitters.iter().map(|(emitter, _)| *emitter);
            let additive = Additive::new(kinds.collect(), &definition.physical, options.white);
            mapper.additive = Some(additive);
        }
        let visible = |(emitter, _): &(EmitterKind, Output)| *emitter != EmitterKind::Uv;
        mapper.dimming = if !mapper.dimmers.is_empty() {
            Dimming::Channels
        } else if mapper.emitters.iter().any(visible) {
            Dimming::Emitters
        } else {
            Dimming::Shutter
        };
        mapper
    }

    /// Sets a fixture's channels.
    pub fn map(&self, values: &AttributeValues, slots: &mut [u8]) {
        for (slot, default) in slots.iter_mut().zip(&self.defaults) {
            *slot = *default;
        }
        let dimmer = match values.get(Attribute::Dimmer) {
            Some(AttributeValue::Scalar(value)) => Some(value),
            _ => None,
        };
        if let Some(dimmer) = dimmer {
            for output in &self.dimmers {
                output.set(slots, dimmer);
            }
        }
        self.map_color(values, dimmer, slots);
        self.map_shutter(values, dimmer, slots);
    }

    fn map_color(&self, values: &AttributeValues, dimmer: Option<f32>, slots: &mut [u8]) {
        let color = match values.get(Attribute::Color) {
            Some(AttributeValue::Color(color)) => Some(color),
            _ => None,
        };
        let level = match self.dimming {
            // The defaults must not light it up, as nothing could turn that off.
            Dimming::Emitters => dimmer.unwrap_or(0.0).clamp(0.0, 1.0),
            _ => 1.0,
        };
        let Some(additive) = &self.additive else {
            return;
        };
        let levels = additive.levels(&color.unwrap_or(Color::WHITE));
        for (emitter, output) in &self.emitters {
            let has_default = output.default(&self.defaults) != 0;
            if color.is_none() && has_default && self.dimming != Dimming::Emitters {
                continue;
            }
            output.set(slots, levels[*emitter as usize] * level);
        }
    }

    fn map_shutter(&self, values: &AttributeValues, dimmer: Option<f32>, slots: &mut [u8]) {
        let dark = self.dimming == Dimming::Shutter && dimmer.unwrap_or(0.0) <= 0.0;
        let strobe = match values.get(Attribute::Strobe) {
            Some(AttributeValue::Strobe(strobe)) => Some(strobe),
            _ => None,
        };
        for shutter in &self.shutters {
            if (dark || strobe == Some(Strobe::Closed)) && shutter.has("closed") {
                shutter.set_name(slots, "closed");
            } else if strobe.is_some() || !shutter.has_default {
                shutter.set_name(slots, "open");
            }
        }
    }
}
