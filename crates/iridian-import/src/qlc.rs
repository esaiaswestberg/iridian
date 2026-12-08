//! The fixture definitions of QLC+ (`.qxf`), see
//! <https://github.com/mcallegari/qlcplus/blob/master/resources/schemas/fixture.xsd>.
//!
//! Channels either have a preset that says what they do, or a group and a list of capabilities, which
//! may have presets, too. Where they do not, only their text says what they are, so that is looked at
//! for a few words. What these do not settle is left to `raw()`.

use std::collections::{BTreeMap, HashMap, HashSet};

use iridian_fixtures::{
    AttributePath, BeamAngle, CellLayout, ChannelRange, ChannelSpec, ColorChannel, EmitterKind,
    Physical, RangeValue, Shape, WheelSlot,
};

use crate::{
    draft::{self, Draft, Notes, UNUSED, clean, hex, metres, positive, range, rounded, unique},
    import::{Import, ImportError, Library},
    xml::Element,
};

/// Converts a fixture.
pub fn convert(bytes: &[u8]) -> Result<Import, ImportError> {
    let root = Element::parse(bytes).map_err(ImportError::Damaged)?;
    if root.name != "FixtureDefinition" {
        let what = format!("it is a '{}'", clean(&root.name));
        return Err(ImportError::Damaged(what));
    }
    let text = |name| root.text_of(name).unwrap_or_default();
    let kind = text("Type");
    let mut converter = Converter {
        kind,
        angles: match physical(&root, true).beam_angle {
            Some(BeamAngle::Zoom(angles)) => angles,
            _ => ZOOM,
        },
        channels: HashMap::new(),
        wheels: BTreeMap::new(),
        notes: Notes::default(),
    };
    for channel in root.all("Channel") {
        let name = channel.attribute("Name").unwrap_or_default();
        let converted = converter.channel(name, channel);
        converter.channels.insert(name, converted);
    }
    let mut cells = Cells::new(&root);
    let mut modes = Vec::new();
    if root.all("Mode").count() > MAX_MODES {
        converter.notes.add("All but the first 64 modes");
    }
    for mode in root.all("Mode").take(MAX_MODES) {
        let name = mode.attribute("Name").unwrap_or_default();
        modes.push((name.to_owned(), converter.mode(mode, &mut cells)));
    }
    let author = root.child("Creator").and_then(|c| c.text_of("Author"));
    let mut origin = vec![
        "From a QLC+ fixture definition. Those that come with QLC+ have the Apache 2.0 licence."
            .to_owned(),
    ];
    if let Some(author) = author.filter(|author| !author.is_empty()) {
        origin.push(format!("By {}.", clean(author)));
    }
    let zooms = |c: &ChannelSpec| c.attribute == Some(AttributePath::Zoom);
    let zooms = modes.iter().flat_map(|(_, channels)| channels).any(zooms);
    Draft {
        library: Library::Qlc,
        name: text("Model").into(),
        manufacturer: text("Manufacturer").into(),
        shape: shape(kind),
        physical: physical(&root, zooms),
        wheels: converter.wheels,
        cells: cells.layout(),
        modes,
        origin,
        notes: converter.notes,
    }
    .finish()
}

fn shape(kind: &str) -> Shape {
    match kind {
        "Color Changer" => Shape::Par,
        "Moving Head" => Shape::MovingHead,
        "Scanner" => Shape::Scanner,
        "LED Bar (Beams)" | "LED Bar (Pixels)" => Shape::Bar,
        "Strobe" => Shape::Strobe,
        "Hazer" => Shape::Hazer,
        "Smoke" => Shape::Smoke,
        "Dimmer" => Shape::Dimmer,
        _ => Shape::Other,
    }
}

/// Of the fixture, or else of one of its modes.
fn physical_of(root: &Element) -> Option<&Element> {
    let of_mode = || root.all("Mode").find_map(|mode| mode.child("Physical"));
    root.child("Physical").or_else(of_mode)
}

fn physical(root: &Element, zooms: bool) -> Physical {
    let Some(physical) = physical_of(root) else {
        return Physical::default();
    };
    let number = |child: &str, name: &str| {
        let number = physical.child(child)?.number(name)?;
        positive(&number).then_some(number)
    };
    let size = ["Width", "Height", "Depth"].map(|side| number("Dimensions", side));
    let angles = (number("Lens", "DegreesMin"), number("Lens", "DegreesMax"));
    Physical {
        dimensions: match size {
            [Some(w), Some(h), Some(d)] => Some([w, h, d].map(metres)),
            _ => None,
        },
        weight: number("Dimensions", "Weight"),
        beam_angle: match angles {
            (Some(min), Some(max)) if min < max && zooms => Some(BeamAngle::Zoom([min, max])),
            (_, Some(max)) => Some(BeamAngle::Fixed(max)),
            _ => None,
        },
        pan_range: number("Focus", "PanMax"),
        tilt_range: number("Focus", "TiltMax"),
        ..Physical::default()
    }
}

/// The heads of a fixture. Modes can have different numbers of them.
struct Cells {
    size: Option<[f64; 2]>,
    /// How many there are next to and above each other.
    grid: Option<[usize; 2]>,
    /// How many heads some mode has, and the cell that the first of them is.
    blocks: Vec<(usize, usize)>,
}

/// More than any fixture has, and few enough that a file cannot take up all memory.
const MAX_MODES: usize = 64;
/// One for each value.
const MAX_CAPABILITIES: usize = 256;

/// More than a universe has channels for.
const MAX_HEADS: usize = 512;

impl Cells {
    fn new(root: &Element) -> Self {
        let physical = physical_of(root);
        let pair = |child: &str| {
            let child = physical?.child(child)?;
            let numbers = [child.number("Width")?, child.number("Height")?];
            numbers.iter().all(positive).then_some(numbers)
        };
        Self {
            size: pair("Dimensions").map(|size| size.map(metres)),
            grid: pair("Layout").map(|grid| grid.map(|count| count.min(512.0) as usize)),
            blocks: vec![],
        }
    }

    /// The first cell for a mode with some number of heads.
    fn block(&mut self, count: usize) -> usize {
        if let Some((_, first)) = self.blocks.iter().find(|(other, _)| *other == count) {
            return *first;
        }
        let first = self.blocks.last().map_or(0, |(count, first)| count + first);
        self.blocks.push((count, first));
        first
    }

    fn layout(&self) -> Option<CellLayout> {
        let grids = self.blocks.iter().map(|(count, _)| {
            let [columns, rows] = match self.grid {
                Some([columns, rows]) if columns * rows == *count => [columns, rows],
                _ => [*count, 1],
            };
            let [width, height] = self.size.unwrap_or([0.1 * columns as f64, 0.1]);
            let spacing = match (columns, rows) {
                (1, _) => height / rows as f64,
                (_, 1) => width / columns as f64,
                _ => (width / columns as f64).min(height / rows as f64),
            };
            CellLayout::Grid {
                columns: columns as u32,
                rows: rows as u32,
                spacing: rounded(spacing),
            }
        });
        let mut grids: Vec<_> = grids.collect();
        if grids.len() < 2 {
            return grids.pop();
        }
        let positions = grids.iter().flat_map(CellLayout::positions);
        let positions = positions.map(|position| position.map(rounded)).collect();
        Some(CellLayout::Positions { positions })
    }
}

struct Converter<'a> {
    kind: &'a str,
    /// The narrowest and the widest beam, in degrees.
    angles: [f64; 2],
    /// By name.
    channels: HashMap<&'a str, Converted>,
    wheels: BTreeMap<String, Vec<WheelSlot>>,
    notes: Notes,
}

/// What a channel has turned out to be.
#[derive(Clone)]
struct Converted {
    spec: ChannelSpec,
    /// What it is the lower byte of, if it is.
    fine: Option<String>,
    /// What those that are the lower byte of it have for `fine`.
    family: String,
    /// What its values mean for people, if it has colours to choose from.
    preset: Option<Vec<ChannelRange>>,
}

/// One of the things that a channel can do.
struct Capability<'a> {
    range: [u8; 2],
    preset: &'a str,
    resources: [Option<&'a str>; 2],
    text: String,
    /// The text in lower case, to look for words.
    lower: String,
}

impl Capability<'_> {
    fn new(element: &Element) -> Option<Capability<'_>> {
        let value = |name| Some(element.number(name)?.clamp(0.0, 255.0) as u8);
        let text = clean(&element.text);
        let resource = |name| element.attribute(name);
        Some(Capability {
            range: [value("Min")?, value("Max")?],
            preset: element.attribute("Preset").unwrap_or_default(),
            resources: [
                resource("Res1").or_else(|| resource("Res")),
                resource("Res2"),
            ],
            lower: text.to_lowercase(),
            text,
        })
    }

    fn has(&self, words: &[&str]) -> bool {
        words.iter().any(|word| self.lower.contains(word))
    }

    /// Whether it does nothing.
    fn is_nothing(&self) -> bool {
        let starts = [
            "no ", "nothing", "none", "not ", "unused", "reserved", "idle", "n/a", "empty", "(no",
            "null",
        ];
        self.lower.is_empty() || starts.iter().any(|start| self.lower.starts_with(start))
    }

    fn is_open(&self) -> bool {
        self.preset == "ShutterOpen" || self.has(&["open"]) || self.is_nothing()
    }

    /// Whether something turns or changes by itself, which no attribute is for.
    fn moves(&self) -> bool {
        self.preset.starts_with("Rotation")
            || self.has(&[
                "rotat",
                "rainbow",
                "scroll",
                "cw",
                "spin",
                "flow",
                "speed",
                "chang",
                "cycle",
                "auto",
                "slow",
                "fast",
                "music",
                "sound",
                "bounce",
                "split",
                "index",
                "clockwise",
                "random",
            ])
    }

    fn goes_down(&self) -> bool {
        matches!(self.preset, "BigToSmall" | "FarToNear" | "FastToSlow")
            || self.has(&[
                "big to small",
                "large to small",
                "far to near",
                "far - near",
                "wide to narrow",
                "wide -> narrow",
                "wide-narrow",
                "wide - narrow",
                "max to min",
                "max. to min",
                "diameter max",
                "from max",
                "max. diameter to",
                "open to clos",
                "bright to dark",
                "light to dark",
                "100-0",
                "100 - 0",
                "100% to ",
                "100% - ",
                "100%-",
                "100 to 0",
            ])
    }

    fn hertz(&self, resource: usize) -> Option<f64> {
        let text = self.resources[resource]?.trim();
        let text = text.trim_end_matches(|c: char| c.is_alphabetic());
        let number: f64 = text.trim().parse().ok()?;
        (number.is_finite() && number >= 0.0).then(|| rounded(number))
    }
}

/// How fast a strobe is, if that is only `slow` to `fast`.
const STROBE: [f64; 2] = [1.0, 20.0];

/// How narrow and wide a beam can be, if that is not known. The same is assumed when it is used.
const ZOOM: [f64; 2] = [5.0, 50.0];

fn name(text: impl Into<String>) -> Option<RangeValue> {
    Some(RangeValue::Name(text.into()))
}

fn span(from: f64, to: f64) -> Option<RangeValue> {
    Some(RangeValue::Span([from, to]))
}

impl<'a> Converter<'a> {
    fn channel(&mut self, name: &'a str, element: &Element) -> Converted {
        let mut spec = draft::channel(clean(name));
        let default = element.number("Default");
        spec.default = default
            .map(|value| value.clamp(0.0, 255.0) as u8)
            .filter(|value| *value > 0);
        let capabilities: Vec<_> = element.all("Capability").take(MAX_CAPABILITIES).collect();
        let capabilities: Vec<_> = capabilities
            .into_iter()
            .filter_map(Capability::new)
            .collect();
        for element in element.all("Capability") {
            if element.all("Alias").next().is_some() {
                self.notes.add(format!(
                    "{}: that it changes what other channels do",
                    spec.name
                ));
            }
        }
        let mut converted = Converted {
            spec,
            fine: None,
            family: String::new(),
            preset: None,
        };
        match element.attribute("Preset") {
            Some(preset) => self.preset(preset, &mut converted),
            None => {
                let group = element.child("Group");
                let byte = group.and_then(|group| group.attribute("Byte"));
                let group = group.map_or("", |group| group.text.trim());
                let colour = element.text_of("Colour").unwrap_or_default();
                let family = format!("{group} {colour}");
                if byte == Some("1") {
                    converted.fine = Some(family);
                    return converted;
                }
                converted.family = family;
                self.group(group, colour, &capabilities, &mut converted);
            }
        }
        let has_own_default = |attribute: AttributePath| {
            use AttributePath::*;
            matches!(
                attribute,
                Dimmer | Color(_) | Pan | Tilt | Strobe | Gobo | Prism | Fog | Fan
            )
        };
        let spec = &mut converted.spec;
        if spec.attribute.is_some_and(has_own_default) {
            spec.default = None;
        }
        if spec.attribute.is_none() && capabilities.len() > 1 {
            spec.ranges = described(&capabilities);
        }
        converted
    }

    /// A channel that is fully described by what it is called.
    fn preset(&mut self, preset: &str, converted: &mut Converted) {
        if let Some(coarse) = preset.strip_suffix("Fine") {
            converted.fine = Some(family(coarse));
            return;
        }
        converted.family = family(preset);
        let spec = &mut converted.spec;
        let full = |from, to| vec![range([0, 255], span(from, to))];
        let emitter = |kind| AttributePath::Color(ColorChannel::Emitter(kind));
        spec.attribute = Some(match preset {
            "IntensityMasterDimmer" | "IntensityDimmer" => match self.blows(&spec.name) {
                Some(attribute) => attribute,
                None => AttributePath::Dimmer,
            },
            "IntensityRed" => emitter(EmitterKind::Red),
            "IntensityGreen" => emitter(EmitterKind::Green),
            "IntensityBlue" => emitter(EmitterKind::Blue),
            "IntensityWhite" => white(&spec.name),
            "IntensityAmber" => emitter(EmitterKind::Amber),
            "IntensityUV" => emitter(EmitterKind::Uv),
            "IntensityLime" => emitter(EmitterKind::Lime),
            "IntensityCyan" => AttributePath::Color(ColorChannel::Cyan),
            "IntensityMagenta" => AttributePath::Color(ColorChannel::Magenta),
            "IntensityYellow" => AttributePath::Color(ColorChannel::Yellow),
            "PositionPan" => AttributePath::Pan,
            "PositionTilt" => AttributePath::Tilt,
            "ColorCTOMixer" => AttributePath::Color(ColorChannel::Cto),
            "ColorCTBMixer" => AttributePath::Color(ColorChannel::Ctb),
            "ShutterStrobeSlowFast" => {
                self.notes.add(speed_note(&spec.name));
                AttributePath::Strobe
            }
            "ShutterStrobeFastSlow" => {
                self.notes.add(speed_note(&spec.name));
                let [slow, fast] = STROBE;
                spec.ranges = vec![
                    range([0, 0], name("open")),
                    range([1, 255], span(fast, slow)),
                ];
                AttributePath::Strobe
            }
            "ShutterIrisMinToMax" => AttributePath::Iris,
            "ShutterIrisMaxToMin" => {
                spec.ranges = full(1.0, 0.0);
                AttributePath::Iris
            }
            "BeamFocusNearFar" => AttributePath::Focus,
            "BeamFocusFarNear" => {
                spec.ranges = full(1.0, 0.0);
                AttributePath::Focus
            }
            "BeamZoomSmallBig" => AttributePath::Zoom,
            "BeamZoomBigSmall" => {
                spec.ranges = full(self.angles[1], self.angles[0]);
                AttributePath::Zoom
            }
            "PrismRotationSlowFast" => {
                spec.ranges = full(0.0, 1.0);
                AttributePath::PrismRotation
            }
            "PrismRotationFastSlow" => {
                spec.ranges = full(1.0, 0.0);
                AttributePath::PrismRotation
            }
            "NoFunction" => {
                spec.name = format!("{UNUSED} {}", spec.name);
                return;
            }
            _ => return,
        });
    }

    /// Whether something makes fog or wind.
    fn blows(&self, name: &str) -> Option<AttributePath> {
        if !matches!(self.kind, "Hazer" | "Smoke" | "Fan") {
            return None;
        }
        let name = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if has(&["fan", "blower", "wind"]) {
            Some(AttributePath::Fan)
        } else if has(&[
            "fog",
            "smoke",
            "haze",
            "output",
            "pump",
            "volume",
            "intensity",
            "density",
        ]) {
            Some(AttributePath::Fog)
        } else {
            None
        }
    }

    /// A channel of which only the group is known.
    fn group(
        &mut self,
        group: &str,
        colour: &str,
        capabilities: &[Capability],
        converted: &mut Converted,
    ) {
        let lower = converted.spec.name.to_lowercase();
        let called = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        // Whether all values mean the same thing, or more and more of it.
        let plain = capabilities.len() < 2;
        let emitter = |kind| Some(AttributePath::Color(ColorChannel::Emitter(kind)));
        let subtractive = |part| Some(AttributePath::Color(part));
        if let Some(attribute) = self.blows(&lower)
            && plain
            && matches!(group, "Intensity" | "Effect" | "Speed" | "Beam")
        {
            converted.spec.attribute = Some(attribute);
            return;
        }
        match group {
            "Intensity"
                if plain
                    && matches!(colour, "" | "Generic")
                    && capabilities.iter().any(Capability::goes_down) =>
            {
                self.scalar(AttributePath::Dimmer, capabilities, converted);
            }
            "Intensity" if plain => {
                converted.spec.attribute = match colour {
                    "Red" => emitter(EmitterKind::Red),
                    "Green" => emitter(EmitterKind::Green),
                    "Blue" => emitter(EmitterKind::Blue),
                    "White" => Some(white(&lower)),
                    "Amber" => emitter(EmitterKind::Amber),
                    "UV" => emitter(EmitterKind::Uv),
                    "Lime" => emitter(EmitterKind::Lime),
                    "Cyan" => subtractive(ColorChannel::Cyan),
                    "Magenta" => subtractive(ColorChannel::Magenta),
                    "Yellow" => subtractive(ColorChannel::Yellow),
                    "Indigo" => None,
                    _ if called(&["strobe", "speed", "hue", "saturation", "macro"]) => None,
                    _ => Some(AttributePath::Dimmer),
                };
            }
            "Intensity" if matches!(colour, "" | "Generic") => {
                self.dimmer(capabilities, converted);
            }
            "Pan" | "Tilt"
                if plain && !called(&["speed", "cont", "rotat", "endless", "macro", "effect"]) =>
            {
                converted.spec.attribute = Some(match group {
                    "Pan" => AttributePath::Pan,
                    _ => AttributePath::Tilt,
                });
            }
            "Colour" if plain && called(&["cto"]) => {
                converted.spec.attribute = subtractive(ColorChannel::Cto);
            }
            "Colour" if plain && called(&["ctb"]) => {
                converted.spec.attribute = subtractive(ColorChannel::Ctb);
            }
            "Colour" => self.colours(capabilities, converted),
            "Gobo" if !called(&["rotat", "speed", "index", "shake"]) => {
                self.gobos(capabilities, converted);
            }
            "Shutter" | "Beam" if called(&["iris"]) => {
                self.scalar(AttributePath::Iris, capabilities, converted);
            }
            "Shutter" => self.shutter(capabilities, converted),
            "Beam" if called(&["zoom"]) => {
                self.scalar(AttributePath::Zoom, capabilities, converted);
            }
            "Beam" if called(&["focus"]) => {
                self.scalar(AttributePath::Focus, capabilities, converted);
            }
            "Beam" | "Effect" | "Prism" if called(&["frost"]) => {
                self.scalar(AttributePath::Frost, capabilities, converted);
            }
            "Prism" if called(&["rot", "speed", "index"]) => {
                self.prism_rotation(capabilities, converted);
            }
            "Prism" => self.prisms(capabilities, converted),
            "Maintenance" if !plain => self.control(capabilities, converted),
            _ => {}
        }
    }

    /// Reports what an attribute cannot be set to.
    fn lost(&mut self, capabilities: &[Capability], converted: &Converted) {
        let spec = &converted.spec;
        let Some(attribute) = spec.attribute else {
            return;
        };
        let mut texts: Vec<&str> = Vec::new();
        for capability in capabilities {
            let same = spec.ranges.iter().find(|r| r.range == capability.range);
            let lost = same.is_some_and(|range| range.value.is_none()) && !capability.is_nothing();
            if lost && !texts.contains(&&*capability.text) {
                texts.push(&capability.text);
            }
        }
        if texts.is_empty() {
            return;
        }
        let more = match texts.len().saturating_sub(4) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        texts.truncate(4);
        self.notes.add(format!(
            "{}: what `{}` does not cover, which is {}{more}",
            spec.name,
            attribute.attribute(),
            texts.join("; ")
        ));
    }

    fn set(
        &mut self,
        attribute: AttributePath,
        ranges: Vec<ChannelRange>,
        capabilities: &[Capability],
        converted: &mut Converted,
    ) {
        converted.spec.attribute = Some(attribute);
        converted.spec.ranges = ranges;
        self.lost(capabilities, converted);
    }

    /// A dimmer that does something else as well.
    fn dimmer(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let dims = |capability: &Capability| {
            capability.has(&[
                "dim",
                "intensity",
                "0-100",
                "0 - 100",
                "0% - 100",
                "0 to 100",
                "0%-100",
            ]) && !capability.has(&["strobe", "sound", "speed"])
        };
        let mut dimming = capabilities.iter().filter(|c| dims(c));
        let (Some(dimming), None) = (dimming.next(), dimming.next()) else {
            return;
        };
        let ranges = capabilities.iter().map(|capability| {
            let value = if capability.range == dimming.range {
                match dimming.goes_down() {
                    true => span(1.0, 0.0),
                    false => span(0.0, 1.0),
                }
            } else if capability.preset == "ShutterClose" || capability.has(&["blackout", "closed"])
            {
                Some(RangeValue::Number(0.0))
            } else if capability.preset == "ShutterOpen" || capability.has(&["full", "open"]) {
                Some(RangeValue::Number(1.0))
            } else {
                None
            };
            range(capability.range, value)
        });
        let ranges = ranges.collect();
        self.set(AttributePath::Dimmer, ranges, capabilities, converted);
    }

    /// Colours to choose from, such as on a wheel.
    fn colours(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let mut slots: Vec<WheelSlot> = Vec::new();
        let mut used = HashSet::new();
        let mut ranges = Vec::new();
        let mut open = None;
        for capability in capabilities {
            let color = match capability.preset {
                "ColorMacro" => capability.resources[0].and_then(hex),
                _ => None,
            };
            let value = match color {
                Some(color) => Some(Some(color)),
                None if capability.is_open() && !capability.moves() && open.is_none() => Some(None),
                None => None,
            };
            let Some(color) = value else {
                ranges.push(range(capability.range, None));
                continue;
            };
            let text = match &*capability.text {
                "" => "Open",
                text => text,
            };
            // The same colour twice is the same slot.
            let same = slots.iter().find(|s| s.name == text && s.color == color);
            let slot = match same {
                Some(slot) => slot.name.clone(),
                None => {
                    let name = unique(text, &mut used);
                    slots.push(WheelSlot {
                        name: name.clone(),
                        color,
                    });
                    name
                }
            };
            if color.is_none() {
                open = Some(slot.clone());
            }
            ranges.push(range(capability.range, name(slot)));
        }
        if slots.iter().filter(|slot| slot.color.is_some()).count() < 3 {
            return;
        }
        let wheel = unique_wheel(&converted.spec.name, &self.wheels);
        self.wheels.insert(wheel.clone(), slots);
        converted.spec.wheel = Some(wheel);
        converted.preset = Some(described(capabilities));
        let attribute = AttributePath::Color(ColorChannel::Wheel);
        self.set(attribute, ranges, capabilities, converted);
    }

    fn gobos(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let mut used = HashSet::new();
        // Their names, by their pictures and by their texts.
        let mut pictures: HashMap<&str, Option<String>> = HashMap::new();
        let mut names: HashMap<String, String> = HashMap::new();
        let is_shake = |capability: &Capability| {
            capability.preset == "GoboShakeMacro" || capability.has(&["shak"])
        };
        let is_gobo = |capability: &Capability| {
            let described = capability.preset == "GoboMacro";
            let open = !capability.moves() && capability.is_open();
            let named = capability.preset.is_empty() && !capability.moves();
            (described || open || named) && !is_shake(capability) && !capability.text.is_empty()
        };
        let mut found = HashMap::new();
        for (i, capability) in capabilities.iter().enumerate() {
            if !is_gobo(capability) {
                continue;
            }
            let picture = capability.resources[0].filter(|picture| !picture.is_empty());
            let open = picture.is_some_and(|picture| picture.ends_with("open.svg"));
            let text = match open && !capability.is_open() {
                true => format!("Open ({})", capability.text),
                false => capability.text.clone(),
            };
            let name = unique(&text, &mut used);
            if let Some(picture) = picture {
                let entry = pictures
                    .entry(picture)
                    .or_insert_with(|| Some(name.clone()));
                if entry.as_ref() != Some(&name) {
                    // It could be any of them.
                    *entry = None;
                }
            }
            names.insert(capability.lower.clone(), name.clone());
            found.insert(i, name);
        }
        if found.len() < 2 {
            return;
        }
        let ranges = capabilities.iter().enumerate().map(|(i, capability)| {
            let mut range = range(
                capability.range,
                found.get(&i).cloned().map(RangeValue::Name),
            );
            if is_shake(capability) {
                let text = capability.lower.replace("shaking", "").replace("shake", "");
                let text = text.split(['(', ',', ':']).next().unwrap_or_default();
                let text = text.trim_matches(|c: char| !c.is_alphanumeric());
                let picture = capability.resources[0];
                let base = names
                    .get(text)
                    .cloned()
                    .or_else(|| pictures.get(picture?).cloned().flatten());
                if let Some(base) = base {
                    range.value = name(base);
                    let reversed = capability.has(&["fast to slow", "fast-slow", "fast > slow"]);
                    range.shake = Some(if reversed { [1.0, 0.0] } else { [0.0, 1.0] });
                }
            }
            range
        });
        let ranges = ranges.collect();
        self.set(AttributePath::Gobo, ranges, capabilities, converted);
    }

    fn shutter(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let spec = &mut converted.spec;
        if capabilities.len() < 2 {
            if capabilities
                .iter()
                .all(|c| c.has(&["strob", "slow"]) || c.text.is_empty())
            {
                self.notes.add(speed_note(&spec.name));
                spec.attribute = Some(AttributePath::Strobe);
            }
            return;
        }
        let [slow, fast] = STROBE;
        let mut guessed = false;
        let has_open = capabilities
            .iter()
            .any(|c| c.preset == "ShutterOpen" || c.has(&["open"]));
        let ranges = capabilities.iter().map(|c| {
            let other = c.has(&[
                "random",
                "pulse",
                "sound",
                "music",
                "ramp",
                "lightning",
                "macro",
            ]);
            let value = match c.preset {
                "ShutterOpen" => name("open"),
                "ShutterClose" => name("closed"),
                "StrobeSlowToFast" => {
                    guessed = true;
                    span(slow, fast)
                }
                "StrobeFastToSlow" => {
                    guessed = true;
                    span(fast, slow)
                }
                "StrobeFrequency" => c.hertz(0).map(RangeValue::Number),
                "StrobeFreqRange" => match (c.hertz(0), c.hertz(1)) {
                    (Some(from), Some(to)) => span(from, to),
                    _ => None,
                },
                "" if other => None,
                "" if c.has(&["clos", "blackout", "shut"]) && !c.has(&["open", "strob"]) => {
                    name("closed")
                }
                "" if c.has(&["no strob", "open"]) && !c.has(&["clos"]) => name("open"),
                "" if c.has(&["strob", "flash", "slow"]) => {
                    guessed = true;
                    match c.has(&["fast to slow", "fast-slow", "fast - slow", "fast -> slow"]) {
                        true => span(fast, slow),
                        false => span(slow, fast),
                    }
                }
                "" if c.is_nothing() && !has_open => name("open"),
                _ => None,
            };
            range(c.range, value)
        });
        let ranges: Vec<_> = ranges.collect();
        let useful = ranges.iter().any(|range| match &range.value {
            Some(RangeValue::Name(name)) => name == "closed",
            value => value.is_some(),
        });
        if !useful {
            return;
        }
        if guessed {
            self.notes.add(speed_note(&spec.name));
        }
        self.set(AttributePath::Strobe, ranges, capabilities, converted);
    }

    /// A number that goes from one end to the other.
    fn scalar(
        &mut self,
        attribute: AttributePath,
        capabilities: &[Capability],
        converted: &mut Converted,
    ) {
        let [low, high] = match attribute {
            AttributePath::Zoom => self.angles,
            _ => [0.0, 1.0],
        };
        let slide = |c: &Capability| match c.goes_down() {
            true => span(high, low),
            false => span(low, high),
        };
        if let [] | [_] = capabilities {
            converted.spec.attribute = Some(attribute);
            if let [one] = capabilities
                && one.goes_down()
            {
                converted.spec.ranges = vec![range([0, 255], slide(one))];
            }
            return;
        }
        let slides = |c: &&Capability| {
            let named = ["SmallToBig", "BigToSmall", "NearToFar", "FarToNear"].contains(&c.preset);
            let other = [
                "puls",
                "speed",
                "fast",
                "slow",
                "effect",
                "macro",
                "strob",
                "audio",
                "random",
                "sound",
                "pan",
                "tilt",
                "shake",
                "hyper",
                "insertion",
            ];
            let words = [
                "linear",
                " to ",
                "->",
                "→",
                "0-100",
                ">>",
                "min",
                "max",
                "0%-100",
                "proportional",
                "variable",
                "fixed zoom",
            ];
            named || (c.has(&words) && !c.has(&other))
        };
        let mut sliding = capabilities.iter().filter(slides);
        let (sliding, None) = (sliding.next(), sliding.next()) else {
            return;
        };
        // What can only be on or off is fine, too.
        let switch = capabilities.len() == 2 && attribute == AttributePath::Frost;
        if sliding.is_none() && !switch {
            return;
        }
        let open = match attribute {
            AttributePath::Iris => Some([high, low]),
            AttributePath::Frost => Some([low, high]),
            _ => None,
        };
        let mut off = false;
        let ranges = capabilities.iter().map(|c| {
            let value = match (sliding, open) {
                (Some(sliding), _) if sliding.range == c.range => slide(c),
                (_, Some([open, _]))
                    if (c.is_open() || c.has(&["disable", "off"]))
                        && !c.has(&["puls", "effect", "strob"]) =>
                {
                    off = true;
                    Some(RangeValue::Number(open))
                }
                (None, Some([_, closed])) if off => Some(RangeValue::Number(closed)),
                (_, Some([_, closed])) if ["closed", "100%", "on"].contains(&&*c.lower) => {
                    Some(RangeValue::Number(closed))
                }
                _ => None,
            };
            range(c.range, value)
        });
        let ranges: Vec<_> = ranges.collect();
        if sliding.is_some() || ranges.iter().all(|range| range.value.is_some()) {
            self.set(attribute, ranges, capabilities, converted);
        }
    }

    fn prisms(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let mut used = HashSet::new();
        let ranges = capabilities.iter().map(|capability| {
            let off = capability.preset == "PrismEffectOff"
                || capability.has(&["off", "open"])
                || capability.is_nothing();
            let turns = capability.preset.starts_with("Rotation")
                || capability.has(&["rotat", "cw", "macro", "indexed", "speed"]);
            let value = if off && !capability.has(&["prism 1", "prism 2"]) && used.is_empty() {
                name(unique("Open", &mut used))
            } else if off
                || (turns && capability.preset != "PrismEffectOn")
                || capability.text.is_empty()
            {
                None
            } else {
                name(unique(&capability.text, &mut used))
            };
            range(capability.range, value)
        });
        let ranges: Vec<_> = ranges.collect();
        if ranges.iter().filter(|range| range.value.is_some()).count() >= 2 {
            self.set(AttributePath::Prism, ranges, capabilities, converted);
        }
    }

    fn prism_rotation(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let ranges = capabilities.iter().map(|capability| {
            let value = match capability.preset {
                "RotationStop" => Some(RangeValue::Number(0.0)),
                "RotationClockwise" => Some(RangeValue::Number(1.0)),
                "RotationCounterClockwise" => Some(RangeValue::Number(-1.0)),
                "RotationClockwiseSlowToFast" => span(0.0, 1.0),
                "RotationClockwiseFastToSlow" => span(1.0, 0.0),
                "RotationCounterClockwiseSlowToFast" => span(0.0, -1.0),
                "RotationCounterClockwiseFastToSlow" => span(-1.0, 0.0),
                _ => None,
            };
            range(capability.range, value)
        });
        let ranges: Vec<_> = ranges.collect();
        if ranges
            .iter()
            .any(|r| matches!(r.value, Some(RangeValue::Span(_))))
        {
            self.set(
                AttributePath::PrismRotation,
                ranges,
                capabilities,
                converted,
            );
        }
    }

    /// Such as to reset the fixture.
    fn control(&mut self, capabilities: &[Capability], converted: &mut Converted) {
        let mut used = HashSet::new();
        let ranges = capabilities.iter().map(|capability| {
            let value = match capability.is_nothing() {
                true => None,
                false => name(unique(&capability.text, &mut used)),
            };
            range(capability.range, value)
        });
        let ranges: Vec<_> = ranges.collect();
        if ranges.iter().any(|range| range.value.is_some()) {
            converted.spec.attribute = Some(AttributePath::Control);
            converted.spec.ranges = ranges;
        }
    }

    fn mode(&mut self, mode: &Element, cells: &mut Cells) -> Vec<ChannelSpec> {
        // By their numbers, as they need not be in order.
        let mut names: Vec<Option<&str>> = Vec::new();
        for channel in mode.all("Channel") {
            let number = channel.number("Number").unwrap_or(-1.0);
            if !(0.0..=512.0).contains(&number) {
                continue;
            }
            let index = number as usize;
            if names.len() <= index {
                names.resize(index + 1, None);
            }
            names[index] = Some(channel.text.trim());
        }
        let heads: Vec<HashSet<usize>> = mode
            .all("Head")
            .take(MAX_HEADS)
            .map(|head| {
                let channels = head.all("Channel");
                channels
                    .filter_map(|c| c.text.trim().parse().ok())
                    .collect()
            })
            .collect();
        // Those without channels are in other modes.
        let heads: Vec<_> = heads.into_iter().filter(|head| !head.is_empty()).collect();
        let first = (heads.len() > 1).then(|| cells.block(heads.len()));
        let cell = |index: usize| {
            let mut of = heads
                .iter()
                .enumerate()
                .filter(|(_, head)| head.contains(&index));
            // What several share is for all of them.
            match (of.next(), of.next()) {
                (Some((head, _)), None) => Some(first? + head),
                _ => None,
            }
        };
        let mut used = HashSet::new();
        let mut channels: Vec<Converted> = Vec::new();
        for (i, channel) in names.iter().enumerate() {
            let known = channel.and_then(|name| self.channels.get(name)).cloned();
            let mut converted = known.unwrap_or_else(|| {
                if let Some(name) = channel {
                    self.notes
                        .add(format!("{name}: what it does, as that is missing"));
                }
                Converted {
                    spec: draft::channel(match channel {
                        Some(name) => clean(name),
                        None => format!("{UNUSED} {}", i + 1),
                    }),
                    fine: None,
                    family: String::new(),
                    preset: None,
                }
            });
            converted.spec.name = unique(&converted.spec.name, &mut used);
            converted.spec.cell = cell(i);
            channels.push(converted);
        }
        for i in 0..channels.len() {
            if channels[i].fine.is_some()
                && let Some(coarse) = coarse(&channels, i)
            {
                channels[coarse].spec.fine = Some(channels[i].spec.name.clone());
            }
        }
        prefer_mixing(&mut channels);
        channels.into_iter().map(|channel| channel.spec).collect()
    }
}

fn speed_note(name: &str) -> String {
    format!("{name}: how fast it is, as that is not given in hertz. 1 to 20 Hz are assumed")
}

/// White LEDs may be warm or cold.
fn white(name: &str) -> AttributePath {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    AttributePath::Color(ColorChannel::Emitter(if has(&["warm"]) {
        EmitterKind::WarmWhite
    } else if has(&["cold", "cool"]) {
        EmitterKind::CoolWhite
    } else {
        EmitterKind::White
    }))
}

/// What a channel and its fine channel have in common.
fn family(preset: &str) -> String {
    let directions = [
        "NearFar", "FarNear", "SmallBig", "BigSmall", "MinToMax", "MaxToMin",
    ];
    let end = directions.iter().find_map(|end| preset.strip_suffix(end));
    end.unwrap_or(preset).to_owned()
}

/// The channel that another one is the lower byte of.
fn coarse(channels: &[Converted], fine: usize) -> Option<usize> {
    let wanted = &channels[fine].fine.as_ref()?;
    let cell = channels[fine].spec.cell;
    let free = |channel: &Converted| {
        channel.fine.is_none() && channel.spec.fine.is_none() && channel.spec.attribute.is_some()
    };
    let same =
        |other: &Converted| free(other) && other.spec.cell == cell && other.family == **wanted;
    // Of several, the one before it is most likely.
    let before = (0..fine).rev().find(|other| same(&channels[*other]));
    let found =
        before.or_else(|| (fine + 1..channels.len()).find(|other| same(&channels[*other])))?;
    let dedicated = |text: &str| text.starts_with("Intensity") || text.starts_with("Position");
    let sure = dedicated(wanted) || ["Pan ", "Tilt "].contains(&wanted.as_str());
    // What is in a group can be something else.
    let name = |i: usize| channels[i].spec.name.to_lowercase();
    let first_word = name(found);
    let first_word = first_word.split(' ').next().unwrap_or_default().to_owned();
    (sure || !wanted.contains(' ') || name(fine).contains(&first_word)).then_some(found)
}

/// Fixed colours are only good for what cannot mix its own from red, green and blue.
fn prefer_mixing(channels: &mut [Converted]) {
    let is_emitter = |channel: &Converted| {
        matches!(
            channel.spec.attribute,
            Some(AttributePath::Color(ColorChannel::Emitter(kind))) if matches!(kind, EmitterKind::Red | EmitterKind::Green | EmitterKind::Blue)
        )
    };
    if !channels.iter().any(is_emitter) {
        return;
    }
    for channel in channels {
        if let Some(ranges) = channel.preset.take() {
            channel.spec.attribute = None;
            channel.spec.wheel = None;
            channel.spec.ranges = ranges;
        }
    }
}

fn unique_wheel(wheel: &str, wheels: &BTreeMap<String, Vec<WheelSlot>>) -> String {
    let mut used = wheels.keys().cloned().collect();
    unique(wheel, &mut used)
}

/// What the values of a channel mean for people.
fn described(capabilities: &[Capability]) -> Vec<ChannelRange> {
    let used = capabilities.iter().filter(|c| !c.is_nothing());
    used.map(|c| range(c.range, name(c.text.clone()))).collect()
}

#[cfg(test)]
mod tests;
