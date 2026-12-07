//! Turns the values of attributes into those of channels. See docs/architecture/fixture-model.md.

mod additive;
mod filters;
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
use filters::{CTB, CTO, Temperature, Wheel};
use output::{Output, Ranged};
use serde::{Deserialize, Serialize};

/// What the code can choose about a fixture's channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapperOptions {
    pub white: WhiteStrategy,
    pub invert_pan: bool,
    pub invert_tilt: bool,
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
    /// Cyan, magenta and yellow, by the colour that each takes away: red, green or blue.
    subtractive: Vec<(usize, Output)>,
    wheels: Vec<Wheel>,
    temperatures: Vec<Temperature>,
    shutters: Vec<Ranged>,
    angles: Vec<Angle>,
    /// What dims the fixture.
    dimming: Dimming,
}

/// A channel that turns the fixture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Angle {
    attribute: Attribute,
    output: Output,
    /// From one end to the other, in degrees. Negative if it is inverted.
    range: f32,
    has_default: bool,
}

/// How far fixtures usually turn, in degrees.
const PAN_RANGE: f64 = 540.0;
const TILT_RANGE: f64 = 270.0;

/// The colour temperature of white light without a filter, in kelvin.
const NEUTRAL: f32 = 6500.0;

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
                Some(AttributePath::Color(ColorChannel::Cyan)) => {
                    mapper.subtractive.push((0, output));
                }
                Some(AttributePath::Color(ColorChannel::Magenta)) => {
                    mapper.subtractive.push((1, output));
                }
                Some(AttributePath::Color(ColorChannel::Yellow)) => {
                    mapper.subtractive.push((2, output));
                }
                Some(AttributePath::Color(ColorChannel::Wheel)) => {
                    mapper.wheels.push(Wheel::new(output, channel, definition));
                }
                Some(AttributePath::Color(ColorChannel::Cto)) => {
                    mapper
                        .temperatures
                        .push(Temperature::new(output, channel, CTO));
                }
                Some(AttributePath::Color(ColorChannel::Ctb)) => {
                    mapper
                        .temperatures
                        .push(Temperature::new(output, channel, CTB));
                }
                Some(path @ (AttributePath::Pan | AttributePath::Tilt)) => {
                    let physical = &definition.physical;
                    let (range, invert) = match path {
                        AttributePath::Pan => {
                            (physical.pan_range.unwrap_or(PAN_RANGE), options.invert_pan)
                        }
                        _ => (
                            physical.tilt_range.unwrap_or(TILT_RANGE),
                            options.invert_tilt,
                        ),
                    };
                    mapper.angles.push(Angle {
                        attribute: path.attribute(),
                        output,
                        range: if invert { -range } else { range } as f32,
                        has_default: channel.default.is_some(),
                    });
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
        for angle in &self.angles {
            let value = match values.get(angle.attribute) {
                Some(AttributeValue::Angle(degrees)) => degrees,
                _ if angle.has_default => continue,
                _ => 0.0,
            };
            angle.output.set(slots, 0.5 + value / angle.range);
        }
    }

    fn map_color(&self, values: &AttributeValues, dimmer: Option<f32>, slots: &mut [u8]) {
        let color = match values.get(Attribute::Color) {
            Some(AttributeValue::Color(color)) => Some(color),
            _ => None,
        };
        self.mix(color, dimmer, slots);
        self.filter(color, slots);
    }

    /// Makes a colour by adding light.
    fn mix(&self, color: Option<Color>, dimmer: Option<f32>, slots: &mut [u8]) {
        let Some(additive) = &self.additive else {
            return;
        };
        let level = match self.dimming {
            // The defaults must not light it up, as nothing could turn that off.
            Dimming::Emitters => dimmer.unwrap_or(0.0).clamp(0.0, 1.0),
            _ => 1.0,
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

    /// Makes a colour by taking light away.
    fn filter(&self, color: Option<Color>, slots: &mut [u8]) {
        if let Some(color) = color {
            for (part, output) in &self.subtractive {
                output.set(slots, 1.0 - color.rgb[*part]);
            }
        }
        let is_set = color.is_some();
        // What can mix any colour does not need filters of just some.
        let mixes = !self.subtractive.is_empty()
            || self.additive.as_ref().is_some_and(Additive::is_coloured);
        let color = color.filter(|_| !mixes).unwrap_or(Color::WHITE);
        let temperature = color.temperature();
        for filter in &self.temperatures {
            if is_set || !filter.has_default {
                // Anything else is neither warm nor cool.
                filter.set(slots, temperature.unwrap_or(NEUTRAL));
            }
        }
        // Both at once would be too much.
        let wheel_is_free = temperature.is_none() || self.temperatures.is_empty();
        for wheel in &self.wheels {
            if !is_set && wheel.has_default() {
                continue;
            }
            match mixes || !wheel_is_free {
                true => wheel.set_open(slots),
                false => wheel.set(slots, &color),
            }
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
