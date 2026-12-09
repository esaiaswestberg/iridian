//! Turns the values of attributes into those of channels. See docs/architecture/fixture-model.md.

mod additive;
mod filters;
mod look;
mod output;
mod solve;
#[cfg(test)]
mod tests;

use crate::{
    Attribute, AttributePath, AttributeValue, AttributeValues, BeamAngle, ChannelSpec, Color,
    ColorChannel, EmitterKind, FixtureDefinition, Slot, Strobe, attributes,
};
use additive::Additive;
pub use additive::WhiteStrategy;
use filters::{CTB, CTO, Temperature, Wheel};
pub use look::Look;
use output::{Output, Ranged, Span};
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
    /// Whether it sets only the channels of a cell.
    is_cell: bool,
    dimmers: Vec<Ranged>,
    emitters: Vec<EmitterChannel>,
    /// How colours are mixed from the emitters.
    additive: Option<Additive>,
    /// Cyan, magenta and yellow, by the colour that each takes away: red, green or blue.
    subtractive: Vec<(usize, Output)>,
    wheels: Vec<Wheel>,
    temperatures: Vec<Temperature>,
    shutters: Vec<Ranged>,
    angles: Vec<Angle>,
    scalars: Vec<Scalar>,
    gobos: Choice,
    prisms: Choice,
    controls: Choice,
    /// What dims the fixture.
    dimming: Dimming,
    /// The level of a dimmer if nothing sets it, not even its channel's default.
    level: f32,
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

/// A channel for a light source.
#[derive(Clone, Copy, Debug, PartialEq)]
struct EmitterChannel {
    kind: EmitterKind,
    output: Output,
    has_default: bool,
}

/// A channel for a number.
#[derive(Clone, Debug, PartialEq)]
struct Scalar {
    attribute: Attribute,
    channel: Ranged,
    /// What it means if the definition does not say.
    usual: Span,
}

/// Channels for one of several things.
#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    channels: Vec<Ranged>,
    /// What there is to choose from, by position. This matches `rangeNames` in the SDK.
    names: Vec<String>,
}

impl Choice {
    fn add(&mut self, channel: Ranged) {
        if self.channels.is_empty() {
            self.names = channel.names().into_iter().map(Into::into).collect();
        }
        self.channels.push(channel);
    }

    fn set(&self, slots: &mut [u8], value: Option<AttributeValue>) {
        let is_set = value.is_some();
        let slot = match value {
            Some(AttributeValue::Slot(slot)) => slot,
            _ => Slot {
                index: 0,
                shake: None,
            },
        };
        let Some(name) = self.names.get(usize::from(slot.index)) else {
            return;
        };
        let channels = self.channels.iter();
        for channel in channels.filter(|c| is_set || !c.has_default) {
            match slot.shake {
                Some(speed) => channel.set_name_shaking(slots, name, speed),
                None => channel.set_name(slots, name),
            }
        }
    }
}

/// The beam angles of a fixture that zooms, in degrees, if the definition does not say.
const ZOOM: [f32; 2] = [5.0, 50.0];
/// How bright a dimmer is, if the definition does not say.
const DIMMER: Span = ([0, 255], [0.0, 1.0]);
/// How fast a strobe is, in hertz, if the definition does not say.
const STROBE: Span = ([1, 255], [1.0, 20.0]);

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
    /// How the channels that belong to a cell are set, or those that belong to none. `channels` must be
    /// all those of one of the definition's modes.
    pub fn new(
        definition: &FixtureDefinition,
        channels: &[ChannelSpec],
        options: MapperOptions,
        cell: Option<usize>,
    ) -> Self {
        let mut mapper = Self {
            defaults: channels.iter().map(|c| c.default.unwrap_or(0)).collect(),
            is_cell: cell.is_some(),
            ..Self::default()
        };
        if cell.is_some() && attributes(channels, None).contains(&Attribute::Dimmer) {
            // Cells are lit, so that the dimmer of the whole fixture is all that is needed.
            mapper.level = 1.0;
        }
        for (i, channel) in channels.iter().enumerate() {
            if channel.cell != cell {
                continue;
            }
            let output = Output::new(i, channels);
            match channel.attribute {
                Some(AttributePath::Dimmer) => mapper.dimmers.push(Ranged::new(output, channel)),
                Some(AttributePath::Color(ColorChannel::Emitter(emitter))) => {
                    mapper.emitters.push(EmitterChannel {
                        kind: emitter,
                        output,
                        has_default: channel.default.is_some(),
                    });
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
                        AttributePath::Pan => (physical.pan_range(), options.invert_pan),
                        _ => (physical.tilt_range(), options.invert_tilt),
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
                Some(AttributePath::Gobo) => mapper.gobos.add(Ranged::new(output, channel)),
                Some(AttributePath::Prism) => mapper.prisms.add(Ranged::new(output, channel)),
                Some(AttributePath::Control) => mapper.controls.add(Ranged::new(output, channel)),
                Some(
                    path @ (AttributePath::Zoom
                    | AttributePath::Focus
                    | AttributePath::Iris
                    | AttributePath::Frost
                    | AttributePath::PrismRotation
                    | AttributePath::Fog
                    | AttributePath::Fan),
                ) => {
                    let usual = match (path, definition.physical.beam_angle) {
                        (AttributePath::Zoom, Some(BeamAngle::Zoom(span))) => {
                            span.map(|degrees| degrees as f32)
                        }
                        (AttributePath::Zoom, _) => ZOOM,
                        (AttributePath::PrismRotation, _) => [-1.0, 1.0],
                        _ => [0.0, 1.0],
                    };
                    mapper.scalars.push(Scalar {
                        attribute: path.attribute(),
                        channel: Ranged::new(output, channel),
                        usual: ([0, 255], usual),
                    });
                }
                None => {}
            }
        }
        if !mapper.emitters.is_empty() {
            let kinds = mapper.emitters.iter().map(|emitter| emitter.kind);
            let additive = Additive::new(kinds.collect(), &definition.physical, options.white);
            mapper.additive = Some(additive);
        }
        let visible = |emitter: &EmitterChannel| emitter.kind != EmitterKind::Uv;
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
        // The fixture has set those of its cells, too.
        if !self.is_cell {
            for (slot, default) in slots.iter_mut().zip(&self.defaults) {
                *slot = *default;
            }
        }
        let dimmer = match values.get(Attribute::Dimmer) {
            Some(AttributeValue::Scalar(value)) => Some(value),
            _ => None,
        };
        for channel in &self.dimmers {
            if let Some(level) = dimmer.or_else(|| self.initial_level(channel)) {
                channel.set_number(slots, level, DIMMER);
            }
        }
        self.map_color(values, dimmer, slots);
        self.map_shutter(values, dimmer, slots);
        for scalar in &self.scalars {
            if let Some(AttributeValue::Scalar(value)) = values.get(scalar.attribute) {
                scalar.channel.set_number(slots, value, scalar.usual);
            }
        }
        self.gobos.set(slots, values.get(Attribute::Gobo));
        self.prisms.set(slots, values.get(Attribute::Prism));
        if let Some(AttributeValue::Action(Some(index))) = values.get(Attribute::Control)
            && let Some(name) = self.action(index)
        {
            for channel in &self.controls.channels {
                channel.set_name(slots, name);
            }
        }
        for angle in &self.angles {
            let value = match values.get(angle.attribute) {
                Some(AttributeValue::Angle(degrees)) => degrees,
                _ if angle.has_default => continue,
                _ => 0.0,
            };
            angle.output.set(slots, 0.5 + value / angle.range);
        }
    }

    /// What a dimmer's channel is set to if nothing sets it, unless that is its default.
    fn initial_level(&self, channel: &Ranged) -> Option<f32> {
        (self.level > 0.0 && !channel.has_default).then_some(self.level)
    }

    /// The name of one of the things that `control` can do.
    pub fn action(&self, index: u16) -> Option<&str> {
        let name = self.controls.names.get(usize::from(index));
        name.map(String::as_str)
    }

    /// How long it takes to do that, in seconds. Nothing if that is for as long as it is set.
    pub fn hold(&self, action: &str) -> Option<f64> {
        let channels = self.controls.channels.iter();
        channels.filter_map(|c| c.hold(action)).reduce(f64::max)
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
            Dimming::Emitters => dimmer.unwrap_or(self.level).clamp(0.0, 1.0),
            _ => 1.0,
        };
        let levels = additive.levels(&color.unwrap_or(Color::WHITE));
        for emitter in &self.emitters {
            if color.is_none() && emitter.has_default && self.dimming != Dimming::Emitters {
                continue;
            }
            let amount = levels[emitter.kind as usize] * level;
            emitter.output.set(slots, amount);
        }
    }

    /// Makes a colour by taking light away.
    fn filter(&self, color: Option<Color>, slots: &mut [u8]) {
        if let Some(color) = color {
            for (part, output) in &self.subtractive {
                output.set(slots, 1.0 - color.rgb[*part]);
            }
        }
        if self.temperatures.is_empty() && self.wheels.is_empty() {
            return;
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
        let dark = self.dimming == Dimming::Shutter && dimmer.unwrap_or(self.level) <= 0.0;
        let strobe = match values.get(Attribute::Strobe) {
            Some(AttributeValue::Strobe(strobe)) => Some(strobe),
            _ => None,
        };
        for shutter in &self.shutters {
            if (dark || strobe == Some(Strobe::Closed)) && shutter.has("closed") {
                shutter.set_name(slots, "closed");
                continue;
            }
            match strobe {
                Some(Strobe::Hertz(hertz)) if hertz > 0.0 => {
                    // If it can only be open or closed, that would be one of the two.
                    if !shutter.is_described() || shutter.has_numbers() {
                        shutter.set_number(slots, hertz, STROBE);
                    } else {
                        shutter.set_name(slots, "open");
                    }
                }
                None if shutter.has_default => {}
                _ => shutter.set_name(slots, "open"),
            }
        }
    }
}
