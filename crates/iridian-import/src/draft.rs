//! What all importers have in common: making a valid definition from what they have found.

use std::collections::{BTreeMap, HashSet};

use iridian_fixtures::{
    AttributePath, CellLayout, ChannelRange, ChannelSpec, ColorChannel, EmitterKind,
    FixtureDefinition, HexColor, Physical, RangeValue, Shape, WheelSlot,
};

use crate::import::{Import, ImportError, Library};

/// A definition that may not be valid yet.
pub struct Draft {
    pub library: Library,
    pub name: String,
    pub manufacturer: String,
    pub shape: Shape,
    pub physical: Physical,
    pub wheels: BTreeMap<String, Vec<WheelSlot>>,
    pub cells: Option<CellLayout>,
    pub modes: Vec<(String, Vec<ChannelSpec>)>,
    pub origin: Vec<String>,
    pub notes: Notes,
}

/// What could not be converted, without repeats.
#[derive(Default)]
pub struct Notes(Vec<String>);

impl Notes {
    pub fn add(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.0.contains(&note) {
            self.0.push(note);
        }
    }
}

/// A channel that nothing is known about.
pub fn channel(name: impl Into<String>) -> ChannelSpec {
    ChannelSpec {
        name: name.into(),
        attribute: None,
        cell: None,
        fine: None,
        default: None,
        highlight: None,
        wheel: None,
        ranges: vec![],
    }
}

/// What some of a channel's values mean.
pub fn range(range: [u8; 2], value: Option<RangeValue>) -> ChannelRange {
    ChannelRange {
        range,
        value,
        shake: None,
        hold: None,
    }
}

/// Text in one line, and not too long.
pub fn clean(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").chars().take(100).collect()
}

/// Adds a number to a name that has been used.
pub fn unique(name: &str, used: &mut HashSet<String>) -> String {
    let mut result = name.to_owned();
    let mut number = 2;
    while !used.insert(result.clone()) {
        result = format!("{name} {number}");
        number += 1;
    }
    result
}

/// So that they look right in code.
pub fn rounded(number: f64) -> f64 {
    (number * 10_000.0).round() / 10_000.0
}

/// Millimetres in metres.
pub fn metres(mm: f64) -> f64 {
    rounded(mm / 1000.0)
}

pub fn positive(number: &f64) -> bool {
    *number > 0.0 && number.is_finite()
}

/// A colour such as `#f80` or `#ff8800`.
pub fn hex(color: &str) -> Option<HexColor> {
    let digits = color.strip_prefix('#')?;
    let long = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_owned(),
    };
    HexColor::try_from(format!("#{long}")).ok()
}

const MAX_CHANNELS: usize = 512;
/// How the names of channels start that do nothing.
pub const UNUSED: &str = "Unused";

impl Draft {
    pub fn finish(mut self) -> Result<Import, ImportError> {
        self.check_wheels();
        let mut modes = BTreeMap::new();
        let mut names = HashSet::new();
        let mut raw = Vec::new();
        for (name, mut channels) in std::mem::take(&mut self.modes) {
            let name = match clean(&name) {
                name if name.is_empty() => format!("{}ch", channels.len()),
                name => name,
            };
            if channels.is_empty() || channels.len() > MAX_CHANNELS {
                self.notes.add(match channels.len() {
                    0 => format!("The mode '{name}', as it has no channels"),
                    _ => format!("The mode '{name}', as it has more than 512 channels"),
                });
                continue;
            }
            self.check_channels(&mut channels);
            let fine: HashSet<_> = channels.iter().filter_map(|c| c.fine.clone()).collect();
            for channel in &channels {
                let is_raw = channel.attribute.is_none() && !fine.contains(&channel.name);
                if is_raw && !channel.name.starts_with(UNUSED) && !raw.contains(&channel.name) {
                    raw.push(channel.name.clone());
                }
            }
            modes.insert(unique(&name, &mut names), channels);
        }
        if !raw.is_empty() {
            self.notes.add(format!(
                "These have no attribute, so set them with raw(): {}",
                raw.join(", ")
            ));
        }
        let channels = || modes.values().flatten();
        let wheels: HashSet<_> = channels().filter_map(|c| c.wheel.as_ref()).collect();
        self.wheels.retain(|name, _| wheels.contains(name));
        if channels().all(|channel| channel.cell.is_none()) {
            self.cells = None;
        }
        let or = |text: &str, other: &str| match clean(text) {
            text if text.is_empty() => other.to_owned(),
            text => text,
        };
        let definition = FixtureDefinition {
            name: or(&self.name, "Unnamed"),
            manufacturer: or(&self.manufacturer, "Unknown"),
            shape: self.shape,
            physical: self.physical,
            wheels: self.wheels,
            cells: self.cells,
            modes,
        };
        let import = Import {
            library: self.library,
            definition,
            model: None,
            origin: self.origin,
            notes: self.notes.0,
        };
        import.code()?;
        Ok(import)
    }

    fn check_wheels(&mut self) {
        self.wheels.retain(|_, slots| !slots.is_empty());
        let wheels = self.wheels.values_mut();
        for slots in wheels {
            let mut used = HashSet::new();
            for slot in slots {
                slot.name = unique(&slot.name, &mut used);
            }
        }
    }

    fn check_channels(&mut self, channels: &mut [ChannelSpec]) {
        let mut names = HashSet::new();
        for (i, channel) in channels.iter_mut().enumerate() {
            let name = match clean(&channel.name) {
                name if name.is_empty() => format!("Channel {}", i + 1),
                name => name,
            };
            channel.name = unique(&name, &mut names);
            self.check_ranges(channel);
        }
        self.check_attributes(channels);
        let mut fine = HashSet::new();
        for i in 0..channels.len() {
            let Some(name) = &channels[i].fine else {
                continue;
            };
            let other = channels.iter().position(|c| c.name == *name);
            let valid = other.is_some_and(|other| {
                let other_channel = &channels[other];
                let free = other_channel.attribute.is_none() && other_channel.fine.is_none();
                other != i && free && fine.insert(other)
            });
            if !valid {
                channels[i].fine = None;
            }
        }
    }

    /// Ranges must be in order and not overlap, and those of a wheel must be its slots.
    fn check_ranges(&mut self, channel: &mut ChannelSpec) {
        channel.ranges.retain(|r| r.range[0] <= r.range[1]);
        channel.ranges.sort_by_key(|range| range.range);
        let mut next = 0;
        let mut overlaps = false;
        channel.ranges.retain_mut(|range| {
            let [first, last] = &mut range.range;
            if u16::from(*last) < next {
                overlaps = true;
                return false;
            }
            if u16::from(*first) < next {
                overlaps = true;
                *first = next as u8;
            }
            next = u16::from(*last) + 1;
            true
        });
        if overlaps {
            let name = &channel.name;
            self.notes
                .add(format!("{name}: some values that mean several things"));
        }
        if let Some(wheel) = &channel.wheel {
            match self.wheels.get(wheel) {
                None => channel.wheel = None,
                Some(slots) => {
                    for range in &mut channel.ranges {
                        if let Some(RangeValue::Name(name)) = &range.value
                            && !slots.iter().any(|slot| slot.name == *name)
                        {
                            range.value = None;
                        }
                    }
                }
            }
        }
        let wheel = AttributePath::Color(ColorChannel::Wheel);
        if channel.attribute == Some(wheel) && channel.wheel.is_none() {
            channel.attribute = None;
        }
    }

    /// Some attributes can only have one channel.
    fn check_attributes(&mut self, channels: &mut [ChannelSpec]) {
        let mut used = HashSet::new();
        let is_mixed = |channel: &ChannelSpec| {
            use EmitterKind::{Blue, Green, Red};
            matches!(
                channel.attribute,
                Some(AttributePath::Color(ColorChannel::Emitter(
                    Red | Green | Blue
                )))
            )
        };
        let mixed: HashSet<_> = channels
            .iter()
            .filter(|c| is_mixed(c))
            .map(|c| c.cell)
            .collect();
        for channel in channels {
            use AttributePath::*;
            let Some(attribute) = channel.attribute else {
                continue;
            };
            let problem = match attribute {
                Gobo
                | Prism
                | PrismRotation
                | Control
                | Zoom
                | Focus
                | Iris
                | Frost
                | Color(ColorChannel::Wheel) => {
                    (!used.insert((attribute, channel.cell))).then_some("there is another")
                }
                Color(ColorChannel::Cyan | ColorChannel::Magenta | ColorChannel::Yellow) => {
                    let mixed = mixed.contains(&channel.cell);
                    mixed.then_some("colours are mixed from red, green and blue")
                }
                _ => None,
            };
            if let Some(problem) = problem {
                let name = &channel.name;
                self.notes.add(format!(
                    "{name}: not used for `{}`, as {problem}",
                    attribute.attribute()
                ));
                channel.attribute = None;
                channel.wheel = None;
            }
        }
    }
}
