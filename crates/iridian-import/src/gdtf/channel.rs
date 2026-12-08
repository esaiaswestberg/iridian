//! What channels do.

use std::collections::{BTreeMap, HashMap, HashSet};

use iridian_fixtures::{
    AttributePath, BeamAngle, ChannelRange, ChannelSpec, ColorChannel, EmitterKind, RangeValue,
    WheelSlot,
};

use super::slots_of;
use crate::{
    draft::{self, Notes, clean, range, rounded, unique},
    xml::Element,
};

/// How fast a strobe is, if that is not known.
const STROBE: [f64; 2] = [1.0, 20.0];
/// More than any channel has.
const MAX_STEPS: usize = 1000;

/// The wheels of a fixture.
pub struct Wheels<'a>(BTreeMap<&'a str, Vec<WheelSlot>>);

impl<'a> Wheels<'a> {
    pub fn new(fixture: &'a Element) -> Self {
        let wheels = fixture.child("Wheels");
        let wheels = wheels.iter().flat_map(|wheels| wheels.all("Wheel"));
        let wheels = wheels.filter_map(|wheel| Some((wheel.attribute("Name")?, slots_of(wheel))));
        Self(wheels.collect())
    }

    pub fn definitions(&self) -> BTreeMap<String, Vec<WheelSlot>> {
        let wheels = self.0.iter();
        wheels
            .map(|(name, slots)| (clean(name), slots.clone()))
            .collect()
    }

    /// One of the slots of a wheel, by its number, which starts from 1.
    fn slot(&self, wheel: Option<&str>, number: f64) -> Option<&WheelSlot> {
        if number < 1.0 {
            return None;
        }
        self.0.get(wheel?)?.get(number as usize - 1)
    }
}

/// A channel of a mode.
pub struct Channel<'a> {
    pub spec: ChannelSpec,
    /// The part of the fixture that it is for.
    pub geometry: &'a str,
    /// Which of the fixture's start addresses it is counted from, unless that depends on its part.
    pub part: Option<i64>,
    /// Where its bytes are, from 1.
    pub offsets: Vec<usize>,
    /// The name of its light source.
    pub emitter: Option<&'a str>,
    /// How far it turns, in degrees.
    pub angle: Option<f64>,
    pub zoom: Option<BeamAngle>,
}

/// One of the things that a channel can do.
#[derive(Clone)]
struct Function<'a> {
    attribute: &'a str,
    name: &'a str,
    wheel: Option<&'a str>,
    emitter: Option<&'a str>,
    range: [u8; 2],
    /// What it goes from and to, in the attribute's unit.
    physical: [f64; 2],
    sets: Vec<Set<'a>>,
    /// Another channel, and the values of it for which this applies.
    master: Option<(&'a str, [u8; 2])>,
}

/// Some values of a function.
#[derive(Clone)]
struct Set<'a> {
    name: &'a str,
    range: [u8; 2],
    physical: [Option<f64>; 2],
    /// The number of a slot of the wheel, from 1.
    slot: f64,
}

/// The upper 8 bits of a value such as `32768/2`, and whether there is something in the others.
fn value(text: &str) -> Option<(u8, bool)> {
    let (value, bytes) = text.split_once('/').unwrap_or((text, "1"));
    let value: u64 = value.trim().parse().ok()?;
    // Some say that it is to be repeated or shifted, which is about the same.
    let bytes = bytes.trim().trim_end_matches('s');
    let bits = bytes.parse::<u32>().ok().filter(|b| (1..=4).contains(b))? * 8 - 8;
    let rest = value & ((1 << bits) - 1);
    Some(((value >> bits).min(255) as u8, rest != 0))
}

/// Where a range starts. That of another one ends right before that.
fn start(element: &Element) -> u16 {
    let value = element.attribute("DMXFrom").and_then(value);
    let (value, rest) = value.unwrap_or((0, false));
    u16::from(value) + u16::from(rest)
}

/// Splits values into ranges that start at `starts`, which may be in any order. There are none for those that
/// are empty.
fn split(starts: &[u16], end: u16) -> Vec<Option<[u8; 2]>> {
    let last = |start: u16| {
        let later = starts.iter().filter(|other| **other > start);
        later.min().copied().unwrap_or(end).min(end)
    };
    let mut ranges: Vec<Option<[u8; 2]>> = Vec::new();
    for (i, start) in starts.iter().enumerate() {
        let next = last(*start);
        // Of those that start at the same value, only the last one is real.
        let again = starts[i + 1..].contains(start);
        let valid = *start < next && !again;
        ranges.push(valid.then(|| [*start as u8, (next - 1) as u8]));
    }
    ranges
}

impl<'a> Function<'a> {
    /// Those of a channel.
    fn all(channel: &'a Element) -> Vec<Self> {
        let logical = channel.all("LogicalChannel");
        let functions = logical.flat_map(|logical| logical.all("ChannelFunction"));
        let functions: Vec<_> = functions.take(MAX_STEPS).collect();
        // Those for which another channel has the same values exclude each other.
        let mut groups: Vec<(Master, Vec<&Element>)> = Vec::new();
        for function in functions {
            let master = master_of(function);
            match groups.iter_mut().find(|(other, _)| *other == master) {
                Some((_, group)) => group.push(function),
                None => groups.push((master, vec![function])),
            }
        }
        let mut all = Vec::new();
        for (master, group) in groups {
            let starts: Vec<_> = group.iter().map(|function| start(function)).collect();
            for (function, range) in group.into_iter().zip(split(&starts, 256)) {
                if let Some(range) = range {
                    all.push(Self::new(function, range, master));
                }
            }
        }
        all
    }

    fn new(element: &'a Element, range: [u8; 2], master: Master<'a>) -> Self {
        let number = |element: &Element, name| element.number(name);
        let physical = [
            number(element, "PhysicalFrom").unwrap_or(0.0),
            number(element, "PhysicalTo").unwrap_or(1.0),
        ];
        let sets: Vec<_> = element.all("ChannelSet").take(MAX_STEPS).collect();
        let starts: Vec<_> = sets.iter().map(|set| start(set)).collect();
        let ranges = split(&starts, u16::from(range[1]) + 1);
        let sets = sets.into_iter().zip(ranges).filter_map(|(set, own)| {
            let own = own?;
            let range = [own[0].max(range[0]), own[1].min(range[1])];
            (range[0] <= range[1]).then(|| Set {
                name: set.attribute("Name").unwrap_or_default().trim(),
                range,
                physical: [number(set, "PhysicalFrom"), number(set, "PhysicalTo")],
                slot: number(set, "WheelSlotIndex").unwrap_or(0.0),
            })
        });
        let text = |name| element.attribute(name).filter(|text| !text.is_empty());
        Self {
            attribute: text("Attribute").unwrap_or_default(),
            name: text("Name").unwrap_or_default().trim(),
            wheel: text("Wheel"),
            emitter: text("Emitter"),
            range,
            physical,
            sets: sets.collect(),
            master,
        }
    }

    /// What it goes from and to. What its sets say is more exact.
    fn ends(&self) -> [f64; 2] {
        let first = self
            .sets
            .first()
            .filter(|set| set.range[0] == self.range[0]);
        let first = first.and_then(|set| set.physical[0]);
        let mut last = self.sets.iter().rev().filter(|set| !set.name.is_empty());
        let last = last.next().and_then(|set| set.physical[1]);
        match (first, last) {
            (Some(from), Some(to)) if from != to => [from, to],
            _ => self.physical,
        }
    }

    /// Its sets, or itself if it has none.
    fn steps(&self) -> Vec<Set<'a>> {
        let mut steps = self.sets.clone();
        if steps.is_empty() {
            steps.push(Set {
                name: self.name,
                range: self.range,
                physical: self.physical.map(Some),
                slot: 0.0,
            });
        } else if steps[0].range[0] > self.range[0] {
            let range = [self.range[0], steps[0].range[0] - 1];
            let first = Set {
                name: "",
                range,
                physical: [None; 2],
                slot: 0.0,
            };
            steps.insert(0, first);
        }
        steps
    }

    /// What `raw()` would do, in words.
    fn described(&self) -> Vec<ChannelRange> {
        if is_nothing(self.attribute) {
            return vec![];
        }
        let named: Vec<_> = self.sets.iter().filter(|s| !s.name.is_empty()).collect();
        if named.is_empty() || named.len() > 20 {
            let text = match self.name.is_empty() || self.name.starts_with(self.attribute) {
                true => spaced(self.attribute),
                false => clean(self.name),
            };
            return vec![range(self.range, Some(RangeValue::Name(text)))];
        }
        let named = named.into_iter();
        named
            .map(|set| range(set.range, Some(RangeValue::Name(clean(set.name)))))
            .collect()
    }
}

type Master<'a> = Option<(&'a str, [u8; 2])>;

fn master_of(function: &Element) -> Master<'_> {
    let master = function.attribute("ModeMaster").filter(|m| !m.is_empty())?;
    // It may be one of the channel's functions.
    let channel = master.split('.').next().unwrap_or(master);
    let end = |name| {
        function
            .attribute(name)
            .and_then(value)
            .map(|(value, _)| value)
    };
    let range = [end("ModeFrom").unwrap_or(0), end("ModeTo").unwrap_or(255)];
    Some((channel, range))
}

fn is_nothing(attribute: &str) -> bool {
    attribute == "NoFeature" || attribute.is_empty()
}

/// What an attribute is in Iridian.
fn attribute_of(attribute: &str) -> Option<AttributePath> {
    use AttributePath::*;
    let emitter = |kind| Some(Color(ColorChannel::Emitter(kind)));
    if let Some(color) = attribute.strip_prefix("ColorAdd_") {
        return match color {
            "R" => emitter(EmitterKind::Red),
            "G" => emitter(EmitterKind::Green),
            "B" => emitter(EmitterKind::Blue),
            "W" => emitter(EmitterKind::White),
            "WW" => emitter(EmitterKind::WarmWhite),
            "CW" => emitter(EmitterKind::CoolWhite),
            "RY" => emitter(EmitterKind::Amber),
            "GY" => emitter(EmitterKind::Lime),
            "UV" => emitter(EmitterKind::Uv),
            _ => None,
        };
    }
    // Which one it is of several does not matter.
    let number = attribute.find(|c: char| c.is_ascii_digit());
    let start = number.unwrap_or(attribute.len());
    let rest = attribute[start..].trim_start_matches(|c: char| c.is_ascii_digit());
    Some(match (&attribute[..start], rest) {
        ("Dimmer", "") => Dimmer,
        ("Pan", "") => Pan,
        ("Tilt", "") => Tilt,
        ("Zoom", "") => Zoom,
        ("Focus", "") => Focus,
        ("Iris", "") => Iris,
        ("Frost", "") => Frost,
        ("Fog" | "Haze", "") => Fog,
        ("Fan" | "Blower", "") => Fan,
        ("ColorSub_C" | "ColorRGB_Cyan", "") => Color(ColorChannel::Cyan),
        ("ColorSub_M" | "ColorRGB_Magenta", "") => Color(ColorChannel::Magenta),
        ("ColorSub_Y" | "ColorRGB_Yellow", "") => Color(ColorChannel::Yellow),
        ("ColorRGB_Red", "") => return emitter(EmitterKind::Red),
        ("ColorRGB_Green", "") => return emitter(EmitterKind::Green),
        ("ColorRGB_Blue", "") => return emitter(EmitterKind::Blue),
        ("CTO", "") => Color(ColorChannel::Cto),
        ("CTB", "") => Color(ColorChannel::Ctb),
        ("Color", "") => Color(ColorChannel::Wheel),
        ("Shutter", "" | "Strobe") => Strobe,
        ("Gobo", "" | "SelectShake" | "WheelShake") => Gobo,
        ("Prism", "") => Prism,
        ("Prism", "PosRotate") => PrismRotation,
        ("Control", "") | ("LampControl" | "LampPowerMode", _) => Control,
        (name, "") if name.ends_with("Reset") => Control,
        _ => return None,
    })
}

/// A name for a channel.
fn name_of(attribute: &str) -> String {
    let name = match attribute {
        "ColorAdd_R" | "ColorRGB_Red" => "Red",
        "ColorAdd_G" | "ColorRGB_Green" => "Green",
        "ColorAdd_B" | "ColorRGB_Blue" => "Blue",
        "ColorAdd_W" => "White",
        "ColorAdd_WW" => "Warm white",
        "ColorAdd_CW" => "Cool white",
        "ColorAdd_RY" => "Amber",
        "ColorAdd_GY" => "Lime",
        "ColorAdd_UV" => "UV",
        "ColorSub_C" => "Cyan",
        "ColorSub_M" => "Magenta",
        "ColorSub_Y" => "Yellow",
        "" | "NoFeature" => "Unused",
        _ => return spaced(attribute),
    };
    name.into()
}

/// With spaces between words, such as `Gobo 1 Pos`.
fn spaced(attribute: &str) -> String {
    let mut text = String::new();
    let mut before = ' ';
    for c in attribute.chars().map(|c| if c == '_' { ' ' } else { c }) {
        let starts = (c.is_ascii_uppercase() && before.is_ascii_lowercase())
            || (c.is_ascii_digit() && before.is_ascii_alphabetic())
            || (c.is_ascii_alphabetic() && before.is_ascii_digit());
        if starts {
            text.push(' ');
        }
        text.push(c);
        before = c;
    }
    // Those that there are several of count from the second.
    let text = clean(&text);
    match text.strip_suffix(" 1") {
        Some(only) => only.to_owned(),
        None => text,
    }
}

impl<'a> Channel<'a> {
    /// Nothing if it is not sent.
    pub fn new(
        element: &'a Element,
        all: &[&Element],
        wheels: &Wheels,
        notes: &mut Notes,
    ) -> Option<Self> {
        let offsets = element.attribute("Offset").unwrap_or_default();
        let offsets = offsets.split(',').map(|offset| offset.trim().parse().ok());
        let offsets: Option<Vec<usize>> = offsets.take(4).collect();
        let offsets = offsets.filter(|o| o.iter().all(|o| (1..=10_000).contains(o)))?;
        let logical = element.child("LogicalChannel");
        let main = logical.and_then(|l| l.attribute("Attribute"));
        let functions = Function::all(element);
        let first = functions.iter().map(|f| f.attribute);
        let main = main.filter(|a| !is_nothing(a));
        let main = main.or_else(|| first.clone().find(|a| !is_nothing(a)));
        let main = main.unwrap_or_default();
        let name = name_of(main);
        let functions = relevant(functions, all, &name, notes);

        let mut channel = Self {
            spec: draft::channel(name),
            geometry: element.attribute("Geometry").unwrap_or_default(),
            part: element.number("DMXBreak").map(|part| part as i64),
            offsets,
            emitter: functions.iter().find_map(|function| function.emitter),
            angle: None,
            zoom: None,
        };
        let attribute = functions.iter().find_map(|f| {
            let path = attribute_of(f.attribute);
            path.filter(|path| *path != AttributePath::Control)
        });
        let control = || functions.iter().find_map(|f| attribute_of(f.attribute));
        if let Some(attribute) = attribute.or_else(control) {
            channel.convert(attribute, &functions, wheels, notes);
        }
        if channel.spec.attribute.is_none() {
            let ranges: Vec<_> = functions.iter().flat_map(Function::described).collect();
            channel.spec.ranges = match ranges.len() {
                1 => vec![],
                _ => ranges,
            };
            channel.spec.default = default_of(element).filter(|value| *value > 0);
        } else {
            channel.lost(&functions, notes);
            let keeps = [
                AttributePath::Zoom,
                AttributePath::Focus,
                AttributePath::Control,
            ];
            if keeps.contains(&channel.spec.attribute?) {
                channel.spec.default = default_of(element).filter(|value| *value > 0);
            }
        }
        Some(channel)
    }

    fn convert(
        &mut self,
        attribute: AttributePath,
        functions: &[Function],
        wheels: &Wheels,
        notes: &mut Notes,
    ) {
        use AttributePath::*;
        let name = self.spec.name.clone();
        let own = || {
            let own = functions.iter();
            own.filter(|f| attribute_of(f.attribute) == Some(attribute))
        };
        let Some(first) = own().next() else { return };
        match attribute {
            Pan | Tilt => {
                let [from, to] = first.physical;
                if from > to {
                    notes.add(format!(
                        "{name}: turns the other way, so patch it with `invert{name}`"
                    ));
                }
                self.angle = Some((to - from).abs());
            }
            Color(ColorChannel::Emitter(_))
            | Color(ColorChannel::Cyan | ColorChannel::Magenta | ColorChannel::Yellow) => {}
            Color(ColorChannel::Cto | ColorChannel::Ctb) => {
                // From neutral, so from cold if it makes light warmer.
                let [from, to] = first.physical;
                let warmer = from > to || to <= 1.0;
                if warmer != (attribute == Color(ColorChannel::Cto)) && from.max(to) > 1.0 {
                    return;
                }
            }
            Color(ColorChannel::Wheel) => {
                let Some(wheel) = own().find_map(|f| f.wheel) else {
                    return;
                };
                self.spec.ranges = each(functions, |function, set| {
                    let is_own = attribute_of(function.attribute) == Some(attribute);
                    let slot = wheels.slot(Some(wheel), set.slot).filter(|_| is_own)?;
                    Some(RangeValue::Name(slot.name.clone()))
                });
                if self.spec.ranges.iter().all(|range| range.value.is_none()) {
                    self.spec.ranges = vec![];
                    return;
                }
                self.spec.wheel = Some(clean(wheel));
            }
            Strobe => {
                let Some(ranges) = strobe(functions, &name, notes) else {
                    return;
                };
                self.spec.ranges = ranges;
            }
            Gobo | Prism => {
                let Some(ranges) = choices(attribute, functions, wheels) else {
                    return;
                };
                self.spec.ranges = ranges;
            }
            Control => {
                let mut used = HashSet::new();
                self.spec.ranges = each(functions, |function, set| {
                    if set.name.is_empty() || is_nothing(function.attribute) {
                        return None;
                    }
                    let text = clean(set.name);
                    let lower = text.to_lowercase();
                    let nothing = ["no func", "nofeature", "unused", "reserved", "no feature"];
                    if nothing.iter().any(|start| lower.starts_with(start)) {
                        return None;
                    }
                    Some(RangeValue::Name(unique(&text, &mut used)))
                });
                if self.spec.ranges.iter().all(|range| range.value.is_none()) {
                    self.spec.ranges = vec![];
                    return;
                }
            }
            PrismRotation => {
                let most = own()
                    .flat_map(Function::ends)
                    .fold(0.0, |a: f64, b| a.max(b.abs()));
                if most == 0.0 {
                    return;
                }
                self.spec.ranges = spans(attribute, functions, |n| n / most);
            }
            Zoom => {
                let ends: Vec<_> = own().flat_map(Function::ends).collect();
                let least = ends.iter().copied().fold(f64::MAX, f64::min);
                let most = ends.iter().copied().fold(f64::MIN, f64::max);
                // Otherwise these are no angles.
                if least > 0.0 && most > 1.0 && most < 180.0 && least < most {
                    let angles = [rounded(least), rounded(most)];
                    self.zoom = Some(BeamAngle::Zoom(angles));
                    if !(functions.len() == 1 && first.ends() == [least, most]) {
                        self.spec.ranges = spans(attribute, functions, |n| n);
                    }
                }
            }
            Dimmer | Focus | Iris | Frost | Fog | Fan => {
                let ends = || own().flat_map(Function::ends);
                let most = ends().fold(0.0, |a: f64, b| a.max(b.abs()));
                // Whatever the unit is.
                let scale = if most > 1.0 { most } else { 1.0 };
                let plain = match first.ends() {
                    [from, to] => from < to,
                };
                if functions.len() > 1 || !plain {
                    self.spec.ranges = spans(attribute, functions, |n| (n / scale).clamp(0.0, 1.0));
                }
            }
        }
        self.spec.attribute = Some(attribute);
    }

    /// Notes what cannot be set with its attribute.
    fn lost(&self, functions: &[Function], notes: &mut Notes) {
        let Some(attribute) = self.spec.attribute else {
            return;
        };
        let mut lost: Vec<String> = Vec::new();
        for function in functions {
            let path = attribute_of(function.attribute);
            let same = path.map(|path| path.attribute()) == Some(attribute.attribute());
            let used = self.spec.ranges.iter().any(|range| {
                let within =
                    range.range[0] >= function.range[0] && range.range[1] <= function.range[1];
                within && range.value.is_some()
            });
            if same || used || is_nothing(function.attribute) {
                continue;
            }
            let text = spaced(function.attribute);
            if !lost.contains(&text) {
                lost.push(text);
            }
        }
        if lost.is_empty() {
            return;
        }
        let more = match lost.len().saturating_sub(4) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        lost.truncate(4);
        notes.add(format!(
            "{}: what `{}` does not cover, which is {}{more}",
            self.spec.name,
            attribute.attribute(),
            lost.join("; ")
        ));
    }
}

/// What a channel does as long as others have their defaults. That may be nothing that is known, in which case
/// it is something else that it can do.
fn relevant<'a>(
    functions: Vec<Function<'a>>,
    all: &[&Element],
    name: &str,
    notes: &mut Notes,
) -> Vec<Function<'a>> {
    let mut masters: Vec<Master> = Vec::new();
    for function in &functions {
        if !masters.contains(&function.master) {
            masters.push(function.master);
        }
    }
    if masters.len() < 2 {
        return functions;
    }
    let active = |master: &Master| match master {
        None => true,
        Some((channel, [from, to])) => {
            let channel = all.iter().find(|element| {
                let geometry = element.attribute("Geometry").unwrap_or_default();
                let logical = element.child("LogicalChannel");
                let attribute = logical.and_then(|l| l.attribute("Attribute"));
                format!("{geometry}_{}", attribute.unwrap_or_default()) == *channel
            });
            let value = channel.and_then(|channel| default_of(channel)).unwrap_or(0);
            (*from..=*to).contains(&value)
        }
    };
    let known = |master: &&Master| {
        let mut own = functions.iter().filter(|f| f.master == **master);
        own.any(|function| attribute_of(function.attribute).is_some())
    };
    let chosen = masters.iter().filter(|m| active(m)).find(known);
    let chosen = chosen.or_else(|| masters.iter().find(known));
    let chosen = chosen.or_else(|| masters.iter().find(|m| active(m)));
    let chosen = *chosen.unwrap_or(&masters[0]);
    let others: HashMap<_, ()> = masters
        .iter()
        .flatten()
        .map(|(channel, _)| (channel.rsplit('_').next().unwrap_or(channel), ()))
        .collect();
    let mut others: Vec<_> = others.into_keys().map(spaced).collect();
    others.sort();
    notes.add(format!(
        "{name}: what else it does depending on {}",
        others.join(", ")
    ));
    let mut functions = functions;
    functions.retain(|function| function.master == chosen);
    functions
}

/// The value of a channel when nothing sets it.
fn default_of(channel: &Element) -> Option<u8> {
    let functions = || {
        let logical = channel.all("LogicalChannel");
        logical.flat_map(|logical| logical.all("ChannelFunction"))
    };
    let initial = channel.attribute("InitialFunction").unwrap_or_default();
    let initial = initial.rsplit('.').next().unwrap_or_default();
    let named = functions().find(|f| f.attribute("Name") == Some(initial));
    let function = named.or_else(|| functions().next())?;
    // It was somewhere else in older files.
    let text = function
        .attribute("Default")
        .or(channel.attribute("Default"));
    text.and_then(value).map(|(value, _)| value)
}

/// What the values of a channel mean, for each of its sets. What means the same is put together.
fn each<'a, 'f>(
    functions: &'f [Function<'a>],
    mut meaning: impl FnMut(&'f Function<'a>, &Set<'a>) -> Option<RangeValue>,
) -> Vec<ChannelRange> {
    let mut ranges: Vec<ChannelRange> = Vec::new();
    for function in functions {
        for set in function.steps() {
            let value = meaning(function, &set);
            match ranges.last_mut() {
                Some(last)
                    if last.value == value
                        && u16::from(last.range[1]) + 1 == u16::from(set.range[0]) =>
                {
                    last.range[1] = set.range[1];
                }
                _ => ranges.push(range(set.range, value)),
            }
        }
    }
    ranges
}

/// Those of a number.
fn spans(
    attribute: AttributePath,
    functions: &[Function],
    convert: impl Fn(f64) -> f64,
) -> Vec<ChannelRange> {
    let ranges = functions.iter().map(|function| {
        let own = attribute_of(function.attribute) == Some(attribute);
        let [from, to] = function.ends().map(|n| rounded(convert(n)));
        let value = match from == to {
            true => RangeValue::Number(from),
            false => RangeValue::Span([from, to]),
        };
        range(function.range, own.then_some(value))
    });
    ranges.collect()
}

fn strobe(functions: &[Function], name: &str, notes: &mut Notes) -> Option<Vec<ChannelRange>> {
    let mut ranges = Vec::new();
    let mut guessed = false;
    let text = |text: &str| Some(RangeValue::Name(text.into()));
    for function in functions {
        let digits = |c: char| c.is_ascii_digit();
        let kind = function.attribute.trim_start_matches("Shutter");
        let kind = match function.attribute.starts_with("Shutter") {
            true => kind.trim_start_matches(digits),
            false => "other",
        };
        if kind == "Strobe" {
            let [from, to] = function.ends().map(rounded);
            // These are just how much of it there is.
            let no_unit = from.min(to) <= 0.0 && from.max(to) <= 1.0;
            let value = match no_unit || from == to {
                true => {
                    guessed = true;
                    if from > to {
                        [STROBE[1], STROBE[0]]
                    } else {
                        STROBE
                    }
                }
                false => [from.max(0.0), to.max(0.0)],
            };
            ranges.push(range(function.range, Some(RangeValue::Span(value))));
            continue;
        }
        let plain = kind.is_empty() || is_nothing(function.attribute);
        let steps = function.steps();
        let count = steps.len();
        let named = steps.iter().any(|set| state_of(set.name).is_some());
        for (i, set) in steps.into_iter().enumerate() {
            let physical = set.physical[0].filter(|_| set.physical[0] == set.physical[1]);
            // What has no name goes from one to the other.
            let by_function = match function.physical {
                [0.0, 0.0] => Some("closed"),
                [1.0, 1.0] => Some("open"),
                [0.0, 1.0] if count == 1 && !named => Some("half"),
                _ => None,
            };
            let state = state_of(set.name).or(match physical {
                Some(0.0) if set.name.is_empty() && i > 0 => None,
                Some(0.0) => Some("closed"),
                Some(1.0) => Some("open"),
                _ => by_function,
            });
            match state.filter(|_| plain) {
                Some("half") => {
                    let [first, last] = set.range;
                    let middle = first + (last - first) / 2;
                    ranges.push(range([first, middle], text("closed")));
                    if middle < last {
                        ranges.push(range([middle + 1, last], text("open")));
                    }
                }
                state => ranges.push(range(set.range, state.and_then(text))),
            }
        }
    }
    let useful = |range: &ChannelRange| match &range.value {
        Some(RangeValue::Name(name)) => name == "closed",
        value => value.is_some(),
    };
    if !ranges.iter().any(useful) {
        return None;
    }
    if guessed {
        notes.add(format!(
            "{name}: how fast it is, as that is not given in hertz. 1 to 20 Hz are assumed"
        ));
    }
    Some(joined(ranges))
}

/// Puts together what means the same.
fn joined(ranges: Vec<ChannelRange>) -> Vec<ChannelRange> {
    let mut result: Vec<ChannelRange> = Vec::new();
    for range in ranges {
        match result.last_mut() {
            Some(last)
                if last.value == range.value
                    && !matches!(range.value, Some(RangeValue::Span(_)))
                    && u16::from(last.range[1]) + 1 == u16::from(range.range[0]) =>
            {
                last.range[1] = range.range[1];
            }
            _ => result.push(range),
        }
    }
    result
}

/// Whether a shutter is open, by what that is called.
fn state_of(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    if name.contains("strob") || name.contains("pulse") {
        None
    } else if name.contains("clos") || name.contains("blackout") {
        Some("closed")
    } else if name.contains("open") {
        Some("open")
    } else {
        None
    }
}

/// The gobos or prisms to choose from.
fn choices(
    attribute: AttributePath,
    functions: &[Function],
    wheels: &Wheels,
) -> Option<Vec<ChannelRange>> {
    let mut ranges: Vec<ChannelRange> = Vec::new();
    let is_prism = attribute == AttributePath::Prism;
    for function in functions {
        let own = attribute_of(function.attribute) == Some(attribute);
        let shakes = function.attribute.ends_with("Shake");
        for set in function.steps() {
            let slot = wheels.slot(function.wheel, set.slot);
            let lower = set.name.to_lowercase();
            let none = ["open", "no prism", "off", "no function", "out", "none"];
            let is_none = none.iter().any(|start| lower.starts_with(start));
            // Where a prism is not is not always said.
            let without = is_prism && (is_nothing(function.attribute) || is_none);
            let name = match slot {
                Some(slot) if own => Some(slot.name.clone()),
                _ if without => Some("Open".to_owned()),
                _ if own && !set.name.is_empty() && !set.name.starts_with(function.attribute) => {
                    Some(clean(set.name))
                }
                // One that is just there.
                _ if own && is_prism && function.sets.is_empty() => Some("Prism".to_owned()),
                _ => None,
            };
            let mut range = range(set.range, name.map(RangeValue::Name));
            if shakes && range.value.is_some() {
                range.shake = Some([0.0, 1.0]);
            }
            ranges.push(range);
        }
    }
    let names = ranges.iter().filter_map(|range| match &range.value {
        Some(RangeValue::Name(name)) => Some(name.clone()),
        _ => None,
    });
    let names: HashSet<_> = names.collect();
    (names.len() > 1).then(|| {
        let shaking = ranges.iter().any(|range| range.shake.is_some());
        if shaking { ranges } else { joined(ranges) }
    })
}
