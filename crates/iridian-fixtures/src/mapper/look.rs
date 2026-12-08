//! What a fixture looks like if its attributes have some values.

use super::{
    DIMMER, Dimming, Mapper, NEUTRAL, STROBE,
    additive::Levels,
    output::{Output, Ranged},
};
use crate::{Attribute, AttributeValue, AttributeValues, Color, Strobe};

/// What a part of a fixture looks like. The channels that `map` sets would have it do the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// From 0 to 1. 1 if nothing can dim it.
    pub intensity: f32,
    /// The colour of its light, in amounts of it.
    pub rgb: [f32; 3],
    /// In degrees.
    pub pan: f32,
    pub tilt: f32,
    /// How wide its beam is, in degrees, if it can zoom.
    pub zoom: Option<f32>,
    /// The position of the gobo in its channel's names, unless that is open.
    pub gobo: Option<usize>,
    /// Likewise.
    pub prism: Option<usize>,
    /// How fast and which way the prism turns, from -1 to 1.
    pub prism_rotation: f32,
    /// How many times a second it flashes, or 0.
    pub strobe: f32,
    /// From 0 to 1.
    pub fog: f32,
}

impl Mapper {
    /// Whether it makes light, as far as is known.
    pub fn is_light(&self) -> bool {
        !self.dimmers.is_empty() || !self.shutters.is_empty() || self.has_color()
    }

    /// Whether it decides on the colour of light.
    pub fn has_color(&self) -> bool {
        !self.emitters.is_empty()
            || !self.subtractive.is_empty()
            || !self.wheels.is_empty()
            || !self.temperatures.is_empty()
    }

    /// What it looks like.
    pub fn look(&self, values: &AttributeValues) -> Look {
        let (shutter, strobe) = self.look_of_shutter(values);
        Look {
            intensity: self.level_of(values) * shutter,
            rgb: self.color_of(values),
            pan: self.angle(values, Attribute::Pan),
            tilt: self.angle(values, Attribute::Tilt),
            zoom: self.scalar(values, Attribute::Zoom),
            gobo: self.choice(&self.gobos, values.get(Attribute::Gobo)),
            prism: self.choice(&self.prisms, values.get(Attribute::Prism)),
            prism_rotation: match values.get(Attribute::PrismRotation) {
                Some(AttributeValue::Scalar(speed)) => speed.clamp(-1.0, 1.0),
                _ => 0.0,
            },
            strobe,
            fog: self.scalar(values, Attribute::Fog).unwrap_or(0.0),
        }
    }

    /// What it looks like if some of the fixture's channels have been set to something else than
    /// `map` does. `slots` are all of them.
    pub fn look_of_channels(
        &self,
        values: &AttributeValues,
        slots: &[u8],
        is_raw: impl Fn(usize) -> bool,
    ) -> Look {
        let raw = |output: &Output| output.any(&is_raw);
        let mut look = self.look(values);
        // What is made up of several channels is read from all of them if any is raw.
        let colored = self.color_outputs().any(raw);
        let dimmed = self.dimmers.iter().any(|channel| raw(&channel.output));
        let shuttered = self.shutters.iter().any(|channel| raw(&channel.output));
        if colored || dimmed || shuttered {
            let level = match self.dimming {
                Dimming::Channels if dimmed => {
                    let levels = self
                        .dimmers
                        .iter()
                        .map(|channel| channel.get(slots, DIMMER));
                    levels.fold(0.0, f32::max)
                }
                // The colour has it.
                Dimming::Emitters if colored => 1.0,
                Dimming::Shutter if shuttered => 1.0,
                _ => self.level_of(values),
            };
            let (shutter, strobe) = match shuttered {
                true => self.shutter_at(slots),
                false => self.look_of_shutter(values),
            };
            look.intensity = level * shutter;
            look.strobe = strobe;
        }
        if colored {
            let rgb = self.color_at(slots);
            let brightest = rgb.into_iter().fold(0.0, f32::max);
            look.intensity *= brightest.min(1.0);
            if brightest > 0.0 {
                look.rgb = rgb.map(|part| part / brightest);
            }
        }
        for angle in self.angles.iter().filter(|angle| raw(&angle.output)) {
            let degrees = (angle.output.get(slots) - 0.5) * angle.range;
            match angle.attribute {
                Attribute::Pan => look.pan = degrees,
                _ => look.tilt = degrees,
            }
        }
        for scalar in &self.scalars {
            if raw(&scalar.channel.output) {
                let number = scalar.channel.get(slots, scalar.usual);
                match scalar.attribute {
                    Attribute::Zoom => look.zoom = Some(number),
                    Attribute::Fog => look.fog = number,
                    Attribute::PrismRotation => look.prism_rotation = number.clamp(-1.0, 1.0),
                    _ => {}
                }
            }
        }
        for (choice, chosen) in [
            (&self.gobos, &mut look.gobo),
            (&self.prisms, &mut look.prism),
        ] {
            if let Some(channel) = choice.channels.first()
                && raw(&channel.output)
            {
                let name = channel.name_at(slots[channel.output.index()]);
                let index = name.and_then(|name| choice.names.iter().position(|n| n == name));
                *chosen = index.filter(|index| !is_open(&choice.names[*index]));
            }
        }
        look
    }

    /// What its colour comes from.
    fn color_outputs(&self) -> impl Iterator<Item = &Output> {
        let emitters = self.emitters.iter().map(|emitter| &emitter.output);
        let subtractive = self.subtractive.iter().map(|(_, output)| output);
        let wheels = self.wheels.iter().map(|wheel| wheel.output());
        let temperatures = self.temperatures.iter().map(|filter| filter.output());
        emitters
            .chain(subtractive)
            .chain(wheels)
            .chain(temperatures)
    }

    /// The light that channels make, without a dimmer.
    fn color_at(&self, slots: &[u8]) -> [f32; 3] {
        let mut rgb = match &self.additive {
            Some(additive) => {
                let mut levels = Levels::default();
                for emitter in &self.emitters {
                    levels[emitter.kind as usize] = emitter.output.get(slots);
                }
                additive.sum(&levels)
            }
            None => [1.0; 3],
        };
        for (part, output) in &self.subtractive {
            rgb[*part] *= 1.0 - output.get(slots);
        }
        let mut filter = |filter: [f32; 3]| {
            for (part, filter) in rgb.iter_mut().zip(filter) {
                *part *= filter;
            }
        };
        for wheel in &self.wheels {
            filter(wheel.get(slots).rgb);
        }
        for temperature in &self.temperatures {
            let kelvin = temperature.get(slots);
            // Light is white without one.
            if (kelvin - NEUTRAL).abs() > 1.0 {
                filter(Color::kelvin(kelvin).rgb);
            }
        }
        rgb
    }

    /// How open channels have the shutter, and how fast it flashes.
    fn shutter_at(&self, slots: &[u8]) -> (f32, f32) {
        let mut result = (1.0, 0.0);
        for shutter in &self.shutters {
            let value = slots[shutter.output.index()];
            if shutter.name_at(value) == Some("closed") {
                result.0 = 0.0;
            } else if shutter.is_number(value, STROBE) {
                result.1 = shutter.get(slots, STROBE);
            }
        }
        result
    }

    /// What a channel is if nothing sets it.
    fn default_of(&self, channel: &Ranged) -> u8 {
        let default = self.defaults.get(channel.output.index());
        default.copied().unwrap_or(0)
    }

    fn level_of(&self, values: &AttributeValues) -> f32 {
        let dimmer = match values.get(Attribute::Dimmer) {
            Some(AttributeValue::Scalar(value)) => Some(value.clamp(0.0, 1.0)),
            _ => None,
        };
        match self.dimming {
            Dimming::Channels => dimmer.unwrap_or_else(|| {
                let levels = self.dimmers.iter().map(|channel| {
                    let level = self.initial_level(channel);
                    level.unwrap_or_else(|| channel.number_at(self.default_of(channel), DIMMER))
                });
                levels.fold(0.0, f32::max)
            }),
            Dimming::Emitters => dimmer.unwrap_or(self.level),
            Dimming::Shutter => {
                let closes = self.shutters.iter().any(|shutter| shutter.has("closed"));
                let dark = closes && dimmer.unwrap_or(self.level) <= 0.0;
                if dark { 0.0 } else { 1.0 }
            }
        }
    }

    /// How open the shutter is, and how fast it flashes.
    fn look_of_shutter(&self, values: &AttributeValues) -> (f32, f32) {
        let closes = |shutter: &Ranged| shutter.has("closed");
        match values.get(Attribute::Strobe) {
            Some(AttributeValue::Strobe(Strobe::Closed)) if self.shutters.iter().any(closes) => {
                (0.0, 0.0)
            }
            Some(AttributeValue::Strobe(Strobe::Hertz(hertz))) if hertz > 0.0 => {
                let flashing = |shutter: &&Ranged| !shutter.is_described() || shutter.has_numbers();
                match self.shutters.iter().find(flashing) {
                    Some(shutter) => (1.0, shutter.nearest(hertz, STROBE)),
                    None => (1.0, 0.0),
                }
            }
            Some(_) => (1.0, 0.0),
            None => {
                let closed = |shutter: &&Ranged| {
                    shutter.has_default
                        && shutter.name_at(self.default_of(shutter)) == Some("closed")
                };
                let closed = self.shutters.iter().any(|shutter| closed(&shutter));
                (if closed { 0.0 } else { 1.0 }, 0.0)
            }
        }
    }

    fn color_of(&self, values: &AttributeValues) -> [f32; 3] {
        let color = match values.get(Attribute::Color) {
            Some(AttributeValue::Color(color)) => color,
            _ => Color::WHITE,
        };
        if let Some(additive) = &self.additive {
            return additive.light(&color);
        }
        if !self.subtractive.is_empty() {
            return color.rgb.map(|part| part.clamp(0.0, 1.0));
        }
        // As in `filter`.
        let temperature = color.temperature();
        if temperature.is_some() && !self.temperatures.is_empty() {
            return Color::kelvin(temperature.unwrap_or(NEUTRAL)).rgb;
        }
        let wheel = self.wheels.iter().find_map(|wheel| wheel.nearest(&color));
        wheel.unwrap_or(Color::WHITE).rgb
    }

    fn angle(&self, values: &AttributeValues, attribute: Attribute) -> f32 {
        let Some(angle) = self.angles.iter().find(|a| a.attribute == attribute) else {
            return 0.0;
        };
        let end = angle.range.abs() / 2.0;
        match values.get(attribute) {
            Some(AttributeValue::Angle(degrees)) => degrees.clamp(-end, end),
            _ if angle.has_default => {
                let default = self.defaults.get(angle.output.index()).copied();
                (f32::from(default.unwrap_or(128)) / 255.0 - 0.5) * angle.range
            }
            _ => 0.0,
        }
    }

    /// A number, as far as it can be that. Nothing if there is no channel for it.
    fn scalar(&self, values: &AttributeValues, attribute: Attribute) -> Option<f32> {
        let scalar = self.scalars.iter().find(|s| s.attribute == attribute)?;
        Some(match values.get(attribute) {
            Some(AttributeValue::Scalar(value)) => scalar.channel.nearest(value, scalar.usual),
            _ => {
                let default = self.default_of(&scalar.channel);
                scalar.channel.number_at(default, scalar.usual)
            }
        })
    }

    fn choice(&self, choice: &super::Choice, value: Option<AttributeValue>) -> Option<usize> {
        let index = match value {
            Some(AttributeValue::Slot(slot)) => slot.index.into(),
            _ => {
                let channel = choice.channels.first().filter(|c| c.has_default);
                let name = channel.and_then(|c| c.name_at(self.default_of(c)));
                let default = name.and_then(|name| choice.names.iter().position(|n| n == name));
                default.unwrap_or(0)
            }
        };
        let name = choice.names.get(index)?;
        (!is_open(name)).then_some(index)
    }
}

/// Whether something to choose is nothing in particular.
fn is_open(name: &str) -> bool {
    let name = name.to_lowercase();
    let open = ["open", "none", "off", "no ", "empty"];
    open.iter().any(|start| name.starts_with(start))
}
