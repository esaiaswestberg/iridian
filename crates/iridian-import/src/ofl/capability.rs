//! What the values of a channel mean.

use std::{
    collections::{BTreeMap, HashSet},
    ops::RangeInclusive,
};

use iridian_fixtures::{
    AttributePath, BeamAngle, ChannelRange, ColorChannel, EmitterKind, Physical, RangeValue,
    WheelSlot,
};
use serde_json::{Map, Value};

use super::hex;
use crate::draft::{Notes, clean, range, rounded, unique};

type Capability = Map<String, Value>;

/// How many bytes the values in a file have. Iridian's have one.
#[derive(Clone, Copy, Debug)]
pub struct Resolution(pub u32);

impl Resolution {
    fn byte(self, value: u64) -> u8 {
        (value >> (8 * (self.0 - 1))).min(255) as u8
    }

    /// A value, or a percentage.
    pub fn value(self, value: &Value) -> Option<u8> {
        match value {
            Value::Number(number) => Some(self.byte(number.as_u64()?)),
            Value::String(text) => {
                let percent: f64 = text.strip_suffix('%')?.parse().ok()?;
                Some((percent / 100.0 * 255.0).round() as u8)
            }
            _ => None,
        }
    }

    /// The values that a capability is for.
    pub fn range(self, capability: &Capability) -> RangeInclusive<u8> {
        let [first, last] = self.bytes(capability);
        first..=last
    }

    fn bytes(self, capability: &Capability) -> [u8; 2] {
        let Some(Value::Array(range)) = capability.get("dmxRange") else {
            return [0, 255];
        };
        let value = |i: usize| range.get(i).and_then(|value| self.value(value));
        [value(0).unwrap_or(0), value(1).unwrap_or(255)]
    }
}

/// What a channel has turned out to be.
#[derive(Default)]
pub struct Converted {
    pub attribute: Option<AttributePath>,
    pub wheel: Option<String>,
    pub ranges: Vec<ChannelRange>,
    /// Whether Iridian knows what to do if nothing sets it.
    pub has_default: bool,
    /// If it chooses from fixed colours, what its values mean for people.
    pub preset: Option<Vec<ChannelRange>>,
}

/// What is known about the rest of the fixture.
pub struct Context<'a> {
    /// Whether it makes fog or wind.
    pub blows: bool,
    pub physical: &'a Physical,
    pub wheels: &'a mut BTreeMap<String, Vec<WheelSlot>>,
    /// Whether there are gobos on a wheel.
    pub is_gobo: &'a dyn Fn(&str) -> bool,
    pub notes: &'a mut Notes,
}

/// A part of a channel that is in the file.
struct Part<'a> {
    kind: &'a str,
    range: [u8; 2],
    capability: &'a Capability,
}

impl Part<'_> {
    fn text(&self, key: &str) -> Option<&str> {
        self.capability.get(key)?.as_str()
    }

    fn is(&self, key: &str) -> bool {
        self.capability.get(key) == Some(&Value::Bool(true))
    }

    fn quantity(&self, key: &str) -> Option<Quantity> {
        Quantity::new(self.capability.get(key)?)
    }

    /// What something is at the first and the last value.
    fn span(&self, key: &str) -> Option<[Quantity; 2]> {
        if let Some(value) = self.quantity(key) {
            return Some([value, value]);
        }
        let start = self.quantity(&format!("{key}Start"))?;
        Some([start, self.quantity(&format!("{key}End"))?])
    }

    /// A description for people.
    fn describe(&self) -> String {
        let text = ["effectName", "comment", "effectPreset", "shutterEffect"]
            .iter()
            .find_map(|key| self.text(key));
        let name = match text {
            Some(text) => clean(text),
            None if self.kind == "ColorPreset" => {
                let colors = self.capability.get("colors").and_then(Value::as_array);
                let colors = colors.into_iter().flatten().filter_map(Value::as_str);
                match colors.collect::<Vec<_>>() {
                    colors if colors.is_empty() => "Color preset".into(),
                    colors => clean(&colors.join(" ")),
                }
            }
            None => words(self.kind),
        };
        let spans = ["speed", "duration", "angle", "time", "parameter"];
        let details = spans.iter().find_map(|key| {
            let text = |suffix: &str| match self.capability.get(&format!("{key}{suffix}"))? {
                Value::String(text) => Some(text.clone()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            };
            match (text(""), text("Start"), text("End")) {
                (Some(text), ..) => Some(text),
                (None, Some(start), Some(end)) => Some(format!("{start} to {end}")),
                _ => None,
            }
        });
        match details {
            Some(details) => format!("{name}, {details}"),
            None => name,
        }
    }
}

/// `WheelSlot` becomes `Wheel slot`.
fn words(kind: &str) -> String {
    let mut result = String::new();
    for c in kind.chars() {
        if c.is_uppercase() && !result.is_empty() {
            result.push(' ');
            result.extend(c.to_lowercase());
        } else {
            result.push(c);
        }
    }
    result
}

/// A number with a unit, such as `10Hz`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Quantity {
    number: f64,
    unit: Unit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    None,
    Percent,
    Hertz,
    Degrees,
    Kelvin,
    Seconds,
    Other,
}

impl Quantity {
    fn new(value: &Value) -> Option<Self> {
        let text = match value {
            Value::Number(number) => {
                return Some(Self {
                    number: number.as_f64()?,
                    unit: Unit::None,
                });
            }
            Value::String(text) => text,
            _ => return None,
        };
        let percent = |number: f64| {
            Some(Self {
                number,
                unit: Unit::Percent,
            })
        };
        match text.as_str() {
            "fast reverse" | "fast CCW" | "warm" | "CTO" | "left" | "top" => {
                return percent(-100.0);
            }
            "slow reverse" | "slow CCW" => return percent(-1.0),
            "stop" | "instant" | "off" | "default" | "closed" | "center" | "out" => {
                return percent(0.0);
            }
            "slow" | "slow CW" | "short" | "near" | "dark" | "weak" | "narrow" | "low"
            | "small" => return percent(1.0),
            "fast" | "fast CW" | "long" | "far" | "bright" | "strong" | "wide" | "high" | "big"
            | "cold" | "CTB" | "right" | "bottom" | "in" | "open" => return percent(100.0),
            _ => {}
        }
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(text.len());
        let (number, unit) = text.split_at(end);
        let number: f64 = number.parse().ok()?;
        let (factor, unit) = match unit {
            "" => (1.0, Unit::None),
            "%" => (1.0, Unit::Percent),
            "Hz" => (1.0, Unit::Hertz),
            "bpm" | "rpm" => (1.0 / 60.0, Unit::Hertz),
            "deg" => (1.0, Unit::Degrees),
            "K" => (1.0, Unit::Kelvin),
            "s" => (1.0, Unit::Seconds),
            "ms" => (0.001, Unit::Seconds),
            _ => (1.0, Unit::Other),
        };
        let number = number * factor;
        Some(Self { number, unit })
    }

    /// From 0 to 1, or from -1.
    fn fraction(self) -> Option<f64> {
        match (self.unit, self.number) {
            // That is what `slow` and the like are.
            (Unit::Percent, number) if number.abs() == 1.0 => Some(0.0),
            (Unit::Percent, number) => Some(rounded(number / 100.0)),
            _ => None,
        }
    }

    fn hertz(self) -> Option<f64> {
        (self.unit == Unit::Hertz).then(|| rounded(self.number))
    }

    fn degrees(self) -> Option<f64> {
        (self.unit == Unit::Degrees).then(|| rounded(self.number))
    }
}

/// The angles that a capability goes from and to.
pub fn degrees(capability: &Capability) -> Option<[f64; 2]> {
    let angle = |key| Quantity::new(capability.get(key)?)?.degrees();
    Some([angle("angleStart")?, angle("angleEnd")?])
}

/// A number, or where it goes from and to.
fn numbers([from, to]: [f64; 2]) -> Option<RangeValue> {
    Some(match from == to {
        true => RangeValue::Number(from),
        false => RangeValue::Span([from, to]),
    })
}

/// How fast a strobe is at `slow` and `fast`, as when a definition does not say.
const STROBE: [f64; 2] = [1.0, 20.0];
/// How warm light is at `warm`, `default` and `cold`.
const KELVIN: [f64; 3] = [3200.0, 6500.0, 10_000.0];

/// Finds out what a channel is.
pub fn convert(
    name: &str,
    capabilities: &[Capability],
    resolution: Resolution,
    context: &mut Context,
) -> Converted {
    let parts: Vec<_> = capabilities
        .iter()
        .map(|capability| Part {
            kind: capability
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            range: resolution.bytes(capability),
            capability,
        })
        .collect();
    let parts = &parts[..];
    let has = |kinds: &[&str]| parts.iter().any(|part| kinds.contains(&part.kind));
    let only = |kinds: &[&str]| parts.iter().all(|part| kinds.contains(&part.kind));
    let full = matches!(parts, [part] if part.range == [0, 255]);
    let levels = parts.iter().any(|part| {
        let fixed = part.quantity("brightness").is_some();
        part.kind == "Intensity" && !fixed
    });

    let found = if full && has(&["Pan"]) {
        plain(AttributePath::Pan)
    } else if full && has(&["Tilt"]) {
        plain(AttributePath::Tilt)
    } else if levels {
        dimmer(parts)
    } else if full && has(&["ColorIntensity"]) {
        emitter(&parts[0])
    } else if has(&["WheelSlot"]) {
        wheel(name, parts, context)
    } else if has(&["ShutterStrobe"]) {
        strobe(name, parts, context.notes)
    } else if has(&["Zoom", "BeamAngle"]) {
        zoom(parts, context)
    } else if has(&["Focus"]) {
        scalar(
            AttributePath::Focus,
            parts,
            ["Focus", "distance"],
            name,
            context.notes,
        )
    } else if has(&["Iris"]) {
        scalar(
            AttributePath::Iris,
            parts,
            ["Iris", "openPercent"],
            name,
            context.notes,
        )
    } else if has(&["Frost"]) {
        scalar(
            AttributePath::Frost,
            parts,
            ["Frost", "frostIntensity"],
            name,
            context.notes,
        )
    } else if has(&["Prism"]) {
        prism(parts)
    } else if has(&["PrismRotation"]) {
        prism_rotation(parts)
    } else if has(&["Fog", "FogOutput"]) {
        fog(parts)
    } else if context.blows && only(&["Speed", "Generic", "NoFunction", "Rotation"]) && is_fan(name)
    {
        fan(parts)
    } else if has(&["ColorTemperature"]) && only(&["ColorTemperature", "NoFunction", "Generic"]) {
        temperature(parts)
    } else if has(&["ColorPreset"]) && only(&["ColorPreset", "NoFunction", "Effect", "Generic"]) {
        // Whether that is of use is up to the caller.
        presets(name, parts, context)
    } else if !full && has(&["Maintenance"]) && only(&["Maintenance", "NoFunction", "Generic"]) {
        control(parts)
    } else {
        None
    };
    let Some(found) = found else {
        return Converted {
            ranges: described(parts),
            ..Converted::default()
        };
    };
    lost(name, parts, &found, context.notes);
    found
}

fn plain(attribute: AttributePath) -> Option<Converted> {
    Some(Converted {
        attribute: Some(attribute),
        has_default: true,
        ..Converted::default()
    })
}

/// What the values of a channel without an attribute mean, for people to read.
fn described(parts: &[Part]) -> Vec<ChannelRange> {
    if let [part] = parts
        && part.range == [0, 255]
        && part.text("comment").is_none()
    {
        return vec![];
    }
    let used = parts.iter().filter(|part| part.kind != "NoFunction");
    let ranges = used.map(|part| range(part.range, Some(RangeValue::Name(part.describe()))));
    ranges.collect()
}

/// Reports what an attribute cannot be set to.
fn lost(name: &str, parts: &[Part], found: &Converted, notes: &mut Notes) {
    if found.ranges.is_empty() {
        return;
    }
    let without = found.ranges.iter().filter(|range| range.value.is_none());
    let mut texts: Vec<String> = Vec::new();
    for range in without {
        let part = parts.iter().find(|part| part.range == range.range);
        let part = part.filter(|part| !matches!(part.kind, "NoFunction"));
        if let Some(text) = part.map(Part::describe)
            && !texts.contains(&text)
        {
            texts.push(text);
        }
    }
    if !texts.is_empty() {
        let more = texts.len().saturating_sub(4);
        texts.truncate(4);
        let more = match more {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let attribute = found.attribute.map(|path| path.attribute().name());
        notes.add(format!(
            "{name}: what `{}` does not cover, which is {}{more}",
            attribute.unwrap_or_default(),
            texts.join("; ")
        ));
    }
}

fn dimmer(parts: &[Part]) -> Option<Converted> {
    let ranges = parts.iter().map(|part| {
        let value = match part.kind {
            "Intensity" => {
                let fraction = |quantity: Quantity| match quantity.unit {
                    Unit::Percent => quantity.fraction(),
                    _ => None,
                };
                let span = part.span("brightness").map(|span| span.map(fraction));
                match span {
                    None => numbers([0.0, 1.0]),
                    Some([Some(from), Some(to)]) => numbers([from, to]),
                    // In lumens.
                    Some(_) => numbers([0.0, 1.0]),
                }
            }
            "ShutterStrobe" if part.text("shutterEffect") == Some("Open") => numbers([1.0; 2]),
            "ShutterStrobe" if part.text("shutterEffect") == Some("Closed") => numbers([0.0; 2]),
            _ => None,
        };
        range(part.range, value)
    });
    let ranges: Vec<_> = ranges.collect();
    let simple = range([0, 255], numbers([0.0, 1.0]));
    let mut found = plain(AttributePath::Dimmer)?;
    if ranges != [simple] {
        found.ranges = ranges;
    }
    Some(found)
}

fn emitter(part: &Part) -> Option<Converted> {
    if let Some([from, to]) = part.span("brightness")
        && from.number >= to.number
    {
        return None;
    }
    let emitter = |kind| ColorChannel::Emitter(kind);
    plain(AttributePath::Color(match part.text("color")? {
        "Red" => emitter(EmitterKind::Red),
        "Green" => emitter(EmitterKind::Green),
        "Blue" => emitter(EmitterKind::Blue),
        "White" => emitter(EmitterKind::White),
        "Warm White" => emitter(EmitterKind::WarmWhite),
        "Cold White" => emitter(EmitterKind::CoolWhite),
        "Amber" => emitter(EmitterKind::Amber),
        "Lime" => emitter(EmitterKind::Lime),
        "UV" => emitter(EmitterKind::Uv),
        "Cyan" => ColorChannel::Cyan,
        "Magenta" => ColorChannel::Magenta,
        "Yellow" => ColorChannel::Yellow,
        _ => return None,
    }))
}

/// Gobos, colours or prisms.
fn wheel(name: &str, parts: &[Part], context: &mut Context) -> Option<Converted> {
    let wheel = |part: &Part| part.text("wheel").unwrap_or(name).to_owned();
    let slots: Vec<_> = parts
        .iter()
        .filter(|part| part.kind == "WheelSlot")
        .collect();
    let wheel = wheel(slots.first()?);
    let known = context.wheels.get(&wheel)?;
    let has = |starts: &str| {
        known
            .iter()
            .any(|slot| slot.name.to_lowercase().contains(starts))
    };
    let colored = known.iter().any(|slot| slot.color.is_some());
    let attribute = if colored {
        AttributePath::Color(ColorChannel::Wheel)
    } else if has("prism") {
        AttributePath::Prism
    } else if has("iris") || has("frost") || !(context.is_gobo)(&wheel) {
        // Such as animations, or colours that the file doesn't say.
        return None;
    } else {
        AttributePath::Gobo
    };
    let slot = |part: &Part| {
        if part.text("wheel").is_some_and(|other| other != wheel) {
            return None;
        }
        let number = match part.span("slotNumber")? {
            // It may name the slot only at the start, such as where it turns slowly.
            [from, to] if from == to => from.number,
            _ => return None,
        };
        // What is in between two slots is both.
        let index = (number.fract() == 0.0 && number >= 1.0).then(|| number as usize - 1)?;
        Some(known.get(index)?.name.clone())
    };
    let mut ranges = Vec::new();
    for part in parts {
        let name = slot(part).map(RangeValue::Name);
        let mut range = range(part.range, None);
        match part.kind {
            "WheelSlot" => range.value = name,
            "WheelShake" if attribute == AttributePath::Gobo && name.is_some() => {
                range.value = name;
                let speed = part.span("shakeSpeed").map(|span| span.map(|q| q.number));
                range.shake = Some(match speed {
                    Some([from, to]) if from > to => [1.0, 0.0],
                    Some([from, to]) if from == to => [0.5, 0.5],
                    _ => [0.0, 1.0],
                });
            }
            _ => {}
        }
        ranges.push(range);
    }
    ranges.iter().any(|range| range.value.is_some()).then(|| {
        let first = ranges.iter().find_map(|range| range.value.clone());
        let open = matches!(first, Some(RangeValue::Name(name)) if name.starts_with("Open"));
        Converted {
            has_default: attribute != AttributePath::Gobo || open,
            attribute: Some(attribute),
            wheel: Some(wheel),
            ranges,
            preset: None,
        }
    })
}

fn strobe(name: &str, parts: &[Part], notes: &mut Notes) -> Option<Converted> {
    let effect = |part: &Part, effect: &str| {
        part.kind == "ShutterStrobe" && part.text("shutterEffect") == Some(effect)
    };
    let has_open = parts.iter().any(|part| effect(part, "Open"));
    let mut guessed = false;
    let ranges = parts.iter().map(|part| {
        let special = part.is("soundControlled") || part.is("randomTiming");
        let value = if effect(part, "Open") || part.kind == "NoFunction" && !has_open {
            Some(RangeValue::Name("open".into()))
        } else if effect(part, "Closed") {
            Some(RangeValue::Name("closed".into()))
        } else if effect(part, "Strobe") && !special {
            let span = part.span("speed");
            match span.map(|span| span.map(Quantity::hertz)) {
                Some([Some(from), Some(to)]) if from >= 0.0 && to >= 0.0 => numbers([from, to]),
                _ => {
                    guessed = true;
                    let [slow, fast] = STROBE;
                    let hertz = |fraction: f64| rounded(slow + (fast - slow) * fraction);
                    let span = span.map(|span| span.map(Quantity::fraction));
                    match span {
                        Some([Some(from), Some(to)]) if from >= 0.0 && to >= 0.0 => {
                            numbers([hertz(from), hertz(to)])
                        }
                        Some(_) => None,
                        None => numbers([slow, fast]),
                    }
                }
            }
        } else {
            None
        };
        range(part.range, value)
    });
    let ranges: Vec<_> = ranges.collect();
    let useful = ranges.iter().any(|range| match &range.value {
        Some(RangeValue::Name(name)) => name == "closed",
        value => value.is_some(),
    });
    if !useful {
        return None;
    }
    if guessed {
        notes.add(format!(
            "{name}: how fast it is, as that is not given in hertz. 1 to 20 Hz are assumed"
        ));
    }
    let open = RangeValue::Name("open".into());
    Some(Converted {
        has_default: ranges.iter().any(|r| r.value.as_ref() == Some(&open)),
        attribute: Some(AttributePath::Strobe),
        ranges,
        ..Converted::default()
    })
}

fn zoom(parts: &[Part], context: &Context) -> Option<Converted> {
    let lens = match context.physical.beam_angle {
        Some(BeamAngle::Zoom(angles)) => Some(angles),
        _ => None,
    };
    let mut known = true;
    let mut reversed = false;
    let ranges = parts.iter().map(|part| {
        let angles = match part.kind {
            "Zoom" | "BeamAngle" => part.span("angle"),
            _ => None,
        };
        let value = angles.and_then(|angles| match angles.map(Quantity::degrees) {
            [Some(from), Some(to)] => numbers([from, to]),
            _ => match (angles.map(Quantity::fraction), lens) {
                ([Some(from), Some(to)], Some([min, max])) => {
                    numbers([from, to].map(|fraction| rounded(min + (max - min) * fraction)))
                }
                _ => {
                    known = false;
                    reversed = angles[0].number > angles[1].number;
                    None
                }
            },
        });
        range(part.range, value)
    });
    let mut ranges: Vec<_> = ranges.collect();
    if !known {
        // As if the definition did not say.
        let [min, max] = lens.unwrap_or([5.0, 50.0]);
        match parts {
            [part] if part.range == [0, 255] && reversed => {
                ranges = vec![range([0, 255], numbers([max, min]))];
            }
            [part] if part.range == [0, 255] => ranges = vec![],
            _ => return None,
        }
    }
    Some(Converted {
        attribute: Some(AttributePath::Zoom),
        ranges,
        ..Converted::default()
    })
}

/// From 0 to 1.
fn scalar(
    attribute: AttributePath,
    parts: &[Part],
    [kind, key]: [&str; 2],
    name: &str,
    notes: &mut Notes,
) -> Option<Converted> {
    let ranges = parts.iter().map(|part| {
        let value = match (part.kind == kind, part.span(key)) {
            (false, _) => None,
            (true, None) => numbers([0.0, 1.0]),
            (true, Some(span)) => match span.map(Quantity::fraction) {
                [Some(from), Some(to)] => numbers([from, to]),
                // In metres, for example. Whether it goes up or down is all that counts.
                _ if span[0].number > span[1].number => numbers([1.0, 0.0]),
                _ if span[0].number < span[1].number => numbers([0.0, 1.0]),
                _ => None,
            },
        };
        range(part.range, value)
    });
    let mut ranges: Vec<_> = ranges.collect();
    if !ranges
        .iter()
        .any(|range| matches!(range.value, Some(RangeValue::Span(_))))
    {
        notes.add(format!(
            "{name}: not used for `{}`, as it has only fixed positions",
            attribute.attribute()
        ));
        return None;
    }
    if ranges == [range([0, 255], numbers([0.0, 1.0]))] {
        ranges.clear();
    }
    Some(Converted {
        attribute: Some(attribute),
        ranges,
        ..Converted::default()
    })
}

fn prism(parts: &[Part]) -> Option<Converted> {
    let mut used = HashSet::new();
    let ranges = parts.iter().map(|part| {
        let name = match part.kind {
            "NoFunction" => "Open".into(),
            "Prism" => match part.text("comment").map(clean) {
                Some(comment) if !comment.is_empty() => comment,
                _ => "Prism".into(),
            },
            _ => return range(part.range, None),
        };
        let name = unique(&name, &mut used);
        range(part.range, Some(RangeValue::Name(name)))
    });
    let ranges: Vec<_> = ranges.collect();
    let first = ranges.iter().find_map(|range| range.value.clone());
    Some(Converted {
        has_default: first == Some(RangeValue::Name("Open".into())),
        attribute: Some(AttributePath::Prism),
        ranges,
        ..Converted::default()
    })
}

fn prism_rotation(parts: &[Part]) -> Option<Converted> {
    let speeds = || parts.iter().filter(|part| part.kind == "PrismRotation");
    let speeds = speeds().filter_map(|part| part.span("speed"));
    let hertz = speeds.flatten().filter_map(Quantity::hertz);
    let fastest = hertz.map(f64::abs).fold(0.0, f64::max);
    let ranges = parts.iter().map(|part| {
        let speed = |quantity: Quantity| match quantity.hertz() {
            Some(hertz) if fastest > 0.0 => Some(rounded(hertz / fastest)),
            Some(_) => Some(0.0),
            None => quantity.fraction(),
        };
        let value = match (part.kind, part.span("speed")) {
            ("PrismRotation", Some(span)) => match span.map(speed) {
                [Some(from), Some(to)] => numbers([from, to]),
                _ => None,
            },
            ("NoFunction", _) => numbers([0.0; 2]),
            _ => None,
        };
        range(part.range, value)
    });
    let ranges: Vec<_> = ranges.collect();
    let turns = |range: &ChannelRange| matches!(range.value, Some(RangeValue::Span(_)));
    ranges.iter().any(turns).then_some(Converted {
        attribute: Some(AttributePath::PrismRotation),
        ranges,
        ..Converted::default()
    })
}

fn fog(parts: &[Part]) -> Option<Converted> {
    let amounts = |part: &Part| {
        let span = part.span("fogOutput")?;
        let amount = |quantity: Quantity| match quantity.unit {
            Unit::Percent => quantity.fraction(),
            _ => None,
        };
        match span.map(amount) {
            [Some(from), Some(to)] => Some([from, to]),
            _ => Some([0.0, 1.0]),
        }
    };
    let ranges = parts.iter().map(|part| {
        let value = match (part.kind, parts.len()) {
            ("Fog" | "FogOutput", 1) => numbers(amounts(part).unwrap_or([0.0, 1.0])),
            ("Fog" | "FogOutput", _) => numbers(amounts(part).unwrap_or([1.0; 2])),
            ("NoFunction", _) => numbers([0.0; 2]),
            _ => None,
        };
        range(part.range, value)
    });
    let mut ranges: Vec<_> = ranges.collect();
    if ranges == [range([0, 255], numbers([0.0, 1.0]))] {
        ranges.clear();
    }
    Some(Converted {
        attribute: Some(AttributePath::Fog),
        ranges,
        has_default: true,
        ..Converted::default()
    })
}

pub fn is_fan(name: &str) -> bool {
    let name = name.to_lowercase();
    let mut words = name.split(|c: char| !c.is_alphanumeric());
    words.any(|word| matches!(word, "fan" | "fanspeed" | "blower" | "ventilator"))
}

fn fan(parts: &[Part]) -> Option<Converted> {
    let mut found = plain(AttributePath::Fan)?;
    if let [part] = parts {
        if part.range != [0, 255] {
            return None;
        }
        return Some(found);
    }
    let ranges = parts.iter().map(|part| {
        let value = match (
            part.kind,
            part.span("speed").map(|s| s.map(Quantity::fraction)),
        ) {
            ("NoFunction", _) => numbers([0.0; 2]),
            ("Speed", Some([Some(from), Some(to)])) => numbers([from, to]),
            _ => None,
        };
        range(part.range, value)
    });
    found.ranges = ranges.collect();
    let runs = |range: &ChannelRange| matches!(range.value, Some(RangeValue::Span(_)));
    found.ranges.iter().any(runs).then_some(found)
}

fn temperature(parts: &[Part]) -> Option<Converted> {
    let [warm, neutral, cold] = KELVIN;
    let kelvin = |quantity: Quantity| match quantity.unit {
        Unit::Kelvin if quantity.number > 0.0 => Some(rounded(quantity.number)),
        Unit::Percent => {
            let fraction = quantity.number / 100.0;
            let end = if fraction < 0.0 { warm } else { cold };
            Some(rounded(neutral + (end - neutral) * fraction.abs().min(1.0)))
        }
        _ => None,
    };
    let mut ends = Vec::new();
    let ranges = parts.iter().map(|part| {
        let span = part.span("colorTemperature").map(|span| span.map(kelvin));
        let value = match (part.kind, span) {
            ("ColorTemperature", Some([Some(from), Some(to)])) => {
                ends.extend([from, to]);
                numbers([from, to])
            }
            _ => None,
        };
        range(part.range, value)
    });
    let ranges: Vec<_> = ranges.collect();
    let warmest = ends.iter().copied().fold(f64::INFINITY, f64::min);
    let coldest = ends.iter().copied().fold(0.0, f64::max);
    if warmest >= coldest {
        return None;
    }
    let mut found = plain(AttributePath::Color(match warmest < neutral {
        true => ColorChannel::Cto,
        false => ColorChannel::Ctb,
    }))?;
    found.ranges = ranges;
    Some(found)
}

/// Fixed colours, as if they were on a wheel.
fn presets(name: &str, parts: &[Part], context: &mut Context) -> Option<Converted> {
    let mut slots: Vec<WheelSlot> = Vec::new();
    let mut used = HashSet::new();
    let mut open = None;
    let mut ranges = Vec::new();
    for part in parts {
        let colors = part.capability.get("colors").and_then(Value::as_array);
        let colors = colors.map(|colors| colors.iter().map(|c| c.as_str().and_then(hex)));
        let colors: Vec<_> = colors.into_iter().flatten().collect();
        let value = match (part.kind, &colors[..]) {
            ("ColorPreset", [Some(color)]) => {
                let name = match part.text("comment").map(clean) {
                    Some(comment) if !comment.is_empty() => comment,
                    _ => String::from(*color),
                };
                let name = unique(&name, &mut used);
                slots.push(WheelSlot {
                    name: name.clone(),
                    color: Some(*color),
                });
                Some(RangeValue::Name(name))
            }
            ("NoFunction", _) if open.is_none() => {
                let name = unique("Open", &mut used);
                open = Some(name.clone());
                Some(RangeValue::Name(name))
            }
            _ => None,
        };
        ranges.push(range(part.range, value));
    }
    if slots.len() < 3 {
        return None;
    }
    if let Some(name) = open {
        slots.insert(0, WheelSlot { name, color: None });
    }
    let name = clean(name);
    if context
        .wheels
        .get(&name)
        .is_some_and(|other| *other != slots)
    {
        return None;
    }
    context.wheels.insert(name.clone(), slots);
    Some(Converted {
        attribute: Some(AttributePath::Color(ColorChannel::Wheel)),
        wheel: Some(name),
        ranges,
        has_default: true,
        preset: Some(described(parts)),
    })
}

/// Such as to reset the fixture.
fn control(parts: &[Part]) -> Option<Converted> {
    let mut used = HashSet::new();
    let ranges = parts.iter().map(|part| {
        let comment = part
            .text("comment")
            .map(clean)
            .filter(|text| !text.is_empty());
        let Some(name) = comment.filter(|_| part.kind == "Maintenance") else {
            return range(part.range, None);
        };
        let name = unique(&name, &mut used);
        let mut range = range(part.range, Some(RangeValue::Name(name)));
        let hold = part
            .quantity("hold")
            .filter(|hold| hold.unit == Unit::Seconds);
        range.hold = hold.map(|hold| rounded(hold.number.max(0.0)));
        range
    });
    let ranges: Vec<_> = ranges.collect();
    ranges
        .iter()
        .any(|range| range.value.is_some())
        .then_some(Converted {
            attribute: Some(AttributePath::Control),
            ranges,
            ..Converted::default()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_have_units() {
        let quantity = |text: &str| Quantity::new(&Value::from(text));
        assert_eq!(quantity("120bpm").unwrap().hertz(), Some(2.0));
        assert_eq!(quantity("-10.5deg").unwrap().degrees(), Some(-10.5));
        assert_eq!(quantity("fast CCW").unwrap().fraction(), Some(-1.0));
        assert_eq!(quantity("slow").unwrap().fraction(), Some(0.0));
        assert_eq!(quantity("500ms").unwrap().number, 0.5);
        assert_eq!(quantity("nonsense"), None);
    }

    #[test]
    fn values_are_reduced_to_a_byte() {
        let of = |bytes, json: &str| {
            let capability: Capability = serde_json::from_str(json).unwrap();
            Resolution(bytes).bytes(&capability)
        };
        assert_eq!(of(1, r#"{ "dmxRange": [10, 99] }"#), [10, 99]);
        assert_eq!(of(2, r#"{ "dmxRange": [256, 65535] }"#), [1, 255]);
        assert_eq!(of(1, "{}"), [0, 255]);
        assert_eq!(Resolution(2).value(&Value::from("50%")), Some(128));
        assert_eq!(Resolution(1).value(&Value::from(1000)), Some(255));
    }
}
