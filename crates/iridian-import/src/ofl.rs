//! The Open Fixture Library's format, see
//! <https://github.com/OpenLightingProject/open-fixture-library/blob/master/docs/fixture-format.md>.

mod capability;
mod matrix;

use std::collections::{BTreeMap, HashMap, HashSet};

use iridian_fixtures::{
    AttributePath, BeamAngle, ChannelRange, ChannelSpec, HexColor, Physical, Shape, WheelSlot,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{
    draft::{self, Draft, Notes, UNUSED, clean, rounded, unique},
    import::{Import, ImportError, Library},
};
use capability::{Context, Converted, Resolution};
use matrix::Matrix;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    /// These are only in files that were downloaded from the website.
    manufacturer_key: Option<String>,
    fixture_key: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    physical: PhysicalSpec,
    #[serde(default)]
    matrix: Option<matrix::MatrixSpec>,
    #[serde(default)]
    wheels: BTreeMap<String, WheelSpec>,
    #[serde(default)]
    available_channels: BTreeMap<String, Channel>,
    #[serde(default)]
    template_channels: BTreeMap<String, Channel>,
    #[serde(default)]
    modes: Vec<Mode>,
    #[serde(default)]
    meta: Meta,
    redirect_to: Option<String>,
}

#[derive(Default, Deserialize)]
struct Meta {
    #[serde(default)]
    authors: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PhysicalSpec {
    dimensions: Option<[f64; 3]>,
    weight: Option<f64>,
    lens: Lens,
    matrix_pixels: matrix::PixelSpec,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Lens {
    degrees_min_max: Option<[f64; 2]>,
}

#[derive(Deserialize)]
struct WheelSpec {
    slots: Vec<SlotSpec>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SlotSpec {
    #[serde(rename = "type")]
    kind: String,
    name: Option<String>,
    #[serde(default)]
    colors: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Channel {
    name: Option<String>,
    fine_channel_aliases: Vec<String>,
    dmx_value_resolution: Option<String>,
    default_value: Option<Value>,
    highlight_value: Option<Value>,
    capability: Option<Map<String, Value>>,
    capabilities: Vec<Map<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mode {
    name: String,
    short_name: Option<String>,
    channels: Vec<ModeChannel>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ModeChannel {
    Key(String),
    #[serde(rename_all = "camelCase")]
    Matrix {
        repeat_for: matrix::RepeatFor,
        channel_order: String,
        template_channels: Vec<Option<String>>,
    },
    Unused(()),
}

/// Where a file comes from.
#[derive(Clone, Copy, Debug)]
pub struct Origin<'a> {
    /// The manufacturer's name.
    pub manufacturer: &'a str,
    /// What the manufacturer and the fixture are called in links, if it is from the library.
    pub keys: Option<(&'a str, &'a str)>,
}

/// Whether JSON seems to be in this format.
pub fn is_ofl(json: &Value) -> bool {
    let schema = json.get("$schema").and_then(Value::as_str);
    schema.is_some_and(|schema| schema.contains("open-fixture-library"))
        || json.get("availableChannels").is_some()
        || json.get("templateChannels").is_some()
}

/// What manufacturers are called if it is not known: `american-dj` becomes `American Dj`.
pub fn manufacturer_of_key(key: &str) -> String {
    let words = key.split('-').filter(|word| !word.is_empty());
    let words = words.map(|word| {
        let mut letters = word.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        first.unwrap_or_default() + letters.as_str()
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Converts a fixture.
pub fn convert(json: &str, origin: Option<Origin>) -> Result<Import, ImportError> {
    let mut deserializer = serde_json::Deserializer::from_str(json);
    let fixture: Fixture = serde_path_to_error::deserialize(&mut deserializer)
        .map_err(|e| ImportError::Damaged(e.to_string()))?;
    if let Some(target) = fixture.redirect_to {
        return Err(ImportError::Redirect(target));
    }
    let keys = origin.and_then(|origin| origin.keys).or_else(|| {
        let manufacturer = fixture.manufacturer_key.as_deref()?;
        Some((manufacturer, fixture.fixture_key.as_deref()?))
    });
    let manufacturer = match (origin, &fixture.manufacturer_key) {
        (Some(origin), _) => origin.manufacturer.to_owned(),
        (None, Some(key)) => manufacturer_of_key(key),
        (None, None) => String::new(),
    };
    let mut about = vec![match keys {
        Some((manufacturer, fixture)) => format!(
            "From the Open Fixture Library (MIT licence): https://open-fixture-library.org/{manufacturer}/{fixture}"
        ),
        None => "From the Open Fixture Library (MIT licence).".into(),
    }];
    if !fixture.meta.authors.is_empty() {
        about.push(format!("By {}.", fixture.meta.authors.join(", ")));
    }
    let matrix = fixture.matrix.as_ref().map(Matrix::new).transpose()?;
    let mut converter = Converter {
        fixture: &fixture,
        matrix,
        channels: HashMap::new(),
        fine: HashMap::new(),
        switching: HashMap::new(),
        presets: HashMap::new(),
        groups: vec![],
        wheels: wheels(&fixture.wheels),
        physical: Physical::default(),
        notes: Notes::default(),
    };
    converter.find_channels();
    converter.physical = converter.physical();
    let mut modes = Vec::new();
    for mode in &fixture.modes {
        let name = mode.short_name.as_ref().unwrap_or(&mode.name);
        modes.push((name.clone(), converter.mode(mode)));
    }
    let zooms = |channel: &ChannelSpec| channel.attribute == Some(AttributePath::Zoom);
    let mut physical = converter.physical.clone();
    if let Some(BeamAngle::Zoom([_, max])) = physical.beam_angle
        && !modes.iter().flat_map(|(_, channels)| channels).any(zooms)
    {
        // It has several lenses.
        physical.beam_angle = Some(BeamAngle::Fixed(max));
    }
    let cells = converter.matrix.as_ref().map(|matrix| {
        let spec = &fixture.physical;
        let size = spec.dimensions;
        matrix.layout(&spec.matrix_pixels, size, &converter.groups)
    });
    let mut channels = modes.iter().flat_map(|(_, channels)| channels);
    if let Some((_, true)) = cells
        && channels.any(|channel| channel.cell.is_some())
    {
        converter
            .notes
            .add("How far apart the cells are is not known, so 10 cm is assumed");
    }
    Draft {
        library: Library::Ofl,
        name: fixture.name.clone(),
        manufacturer,
        shape: shape(&fixture.categories),
        physical,
        wheels: converter.wheels,
        cells: cells.map(|(cells, _)| cells),
        modes,
        origin: about,
        notes: converter.notes,
    }
    .finish()
}

fn shape(categories: &[String]) -> Shape {
    let has = |name: &str| categories.iter().any(|category| category == name);
    // Those that say the most first.
    for (name, shape) in [
        ("Moving Head", Shape::MovingHead),
        ("Scanner", Shape::Scanner),
        ("Barrel Scanner", Shape::Scanner),
        ("Hazer", Shape::Hazer),
        ("Smoke", Shape::Smoke),
        ("Pixel Bar", Shape::Bar),
        ("Blinder", Shape::Blinder),
    ] {
        if has(name) {
            return shape;
        }
    }
    let shapes = categories.iter().find_map(|name| match name.as_str() {
        "Color Changer" => Some(Shape::Par),
        "Strobe" => Some(Shape::Strobe),
        "Dimmer" => Some(Shape::Dimmer),
        "Effect" | "Flower" | "Laser" | "Matrix" | "Stand" | "Fan" => Some(Shape::Other),
        _ => None,
    });
    shapes.unwrap_or_default()
}

/// Millimetres in metres.
fn metres(mm: f64) -> f64 {
    rounded(mm / 1000.0)
}

fn positive(number: &f64) -> bool {
    *number > 0.0 && number.is_finite()
}

pub fn hex(color: &str) -> Option<HexColor> {
    let digits = color.strip_prefix('#')?;
    let long = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_owned(),
    };
    HexColor::try_from(format!("#{long}")).ok()
}

fn wheels(wheels: &BTreeMap<String, WheelSpec>) -> BTreeMap<String, Vec<WheelSlot>> {
    let wheels = wheels.iter().map(|(name, wheel)| {
        let mut used = HashSet::new();
        let slots = wheel.slots.iter().enumerate().map(|(i, slot)| {
            let colors: Vec<_> = slot.colors.iter().filter_map(|color| hex(color)).collect();
            let name = match (&slot.name, colors.first()) {
                (Some(name), _) => clean(name),
                (None, Some(color)) if slot.kind == "Color" => String::from(*color),
                _ if matches!(&*slot.kind, "Open" | "Closed") => slot.kind.clone(),
                _ => format!("{} {i}", clean(&slot.kind)),
            };
            WheelSlot {
                name: unique(&name, &mut used),
                // Several are next to each other.
                color: if colors.len() == 1 {
                    Some(colors[0])
                } else {
                    None
                },
            }
        });
        (name.clone(), slots.collect())
    });
    wheels.collect()
}

struct Converter<'a> {
    fixture: &'a Fixture,
    matrix: Option<Matrix>,
    /// By key, with those that are made from templates.
    channels: HashMap<String, Known>,
    /// The channels that others are the lower bytes of, and which, from 0.
    fine: HashMap<String, (String, usize)>,
    /// What else switching channels depend on.
    switching: HashMap<String, Switch>,
    /// What the values of channels mean for people, if they choose from fixed colours.
    presets: HashMap<String, Vec<ChannelRange>>,
    /// The groups of pixels that are cells of their own.
    groups: Vec<usize>,
    wheels: BTreeMap<String, Vec<WheelSlot>>,
    physical: Physical,
    notes: Notes,
}

struct Known {
    channel: Channel,
    pixel: Option<matrix::Pixel>,
}

/// A channel that does what another one says.
#[derive(Default)]
struct Switch {
    trigger: String,
    /// The channels that it can be.
    options: Vec<String>,
    /// The one that it usually is.
    usual: Option<String>,
}

impl Converter<'_> {
    fn find_channels(&mut self) {
        let templates = &self.fixture.template_channels;
        if let Some(matrix) = &self.matrix {
            for (key, pixel) in matrix.names() {
                for (template, channel) in templates {
                    let name = |text: &str| text.replace("$pixelKey", key);
                    let channel = channel.clone().rename(&name);
                    let known = Known {
                        channel,
                        pixel: Some(pixel),
                    };
                    self.channels.insert(name(template), known);
                }
            }
        }
        for (key, channel) in &self.fixture.available_channels {
            let pixel = self.channels.get(key).and_then(|known| known.pixel);
            let channel = channel.clone();
            self.channels.insert(key.clone(), Known { channel, pixel });
        }
        for (key, Known { channel, .. }) in &self.channels {
            for (i, alias) in channel.fine_channel_aliases.iter().enumerate() {
                self.fine.insert(alias.clone(), (key.clone(), i));
            }
            let resolution = channel.resolution();
            let default = channel.default_value.as_ref();
            let default = default.and_then(|value| resolution.value(value));
            for capability in &channel.capabilities {
                let Some(Value::Object(switches)) = capability.get("switchChannels") else {
                    continue;
                };
                let range = resolution.range(capability);
                let usual = range.contains(&default.unwrap_or(0));
                for (alias, target) in switches {
                    let switch = self.switching.entry(alias.clone()).or_default();
                    switch.trigger.clone_from(key);
                    if let Some(target) = target.as_str() {
                        if !switch.options.iter().any(|option| option == target) {
                            switch.options.push(target.into());
                        }
                        if usual {
                            switch.usual = Some(target.into());
                        }
                    }
                }
            }
        }
    }

    fn physical(&mut self) -> Physical {
        let spec = &self.fixture.physical;
        let size = spec.dimensions.filter(|size| size.iter().all(positive));
        let angles = spec.lens.degrees_min_max;
        let beam_angle = angles.and_then(|[min, max]| match (min, max) {
            _ if !positive(&max) => None,
            (min, max) if min == max || !positive(&min) => Some(BeamAngle::Fixed(max)),
            (min, max) => Some(BeamAngle::Zoom([min, max])),
        });
        let mut physical = Physical {
            dimensions: size.map(|size| size.map(metres)),
            weight: spec.weight.filter(positive),
            beam_angle,
            ..Physical::default()
        };
        let mut keys: Vec<_> = self.channels.keys().collect();
        keys.sort();
        for key in keys {
            let known = &self.channels[key];
            let name = known.channel.name.as_ref().unwrap_or(key);
            for capability in known.channel.all_capabilities() {
                let (kind, range) = match capability.get("type").and_then(Value::as_str) {
                    Some("Pan") => ("pan", &mut physical.pan_range),
                    Some("Tilt") => ("tilt", &mut physical.tilt_range),
                    _ => continue,
                };
                let Some(angles) = capability::degrees(&capability) else {
                    continue;
                };
                let [from, to] = angles;
                if positive(&(to - from).abs()) && range.is_none() {
                    *range = Some(rounded((to - from).abs()));
                }
                if to < from {
                    let invert = if kind == "pan" {
                        "invertPan"
                    } else {
                        "invertTilt"
                    };
                    self.notes.add(format!(
                        "{name}: turns the other way, so use `{invert}: true`"
                    ));
                }
            }
        }
        physical
    }

    fn mode(&mut self, mode: &Mode) -> Vec<ChannelSpec> {
        let keys = self.keys(mode);
        let used: HashSet<_> = keys.iter().flatten().map(String::as_str).collect();
        let mut names = HashSet::new();
        let mut channels: Vec<(String, ChannelSpec)> = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            let mut spec = match key {
                Some(key) => self.channel(key, &used),
                None => draft::channel(format!("{UNUSED} {}", i + 1)),
            };
            spec.name = unique(&clean(&spec.name), &mut names);
            channels.push((key.clone().unwrap_or_default(), spec));
        }
        self.prefer_mixing(&mut channels);
        // These are keys so far.
        let names: HashMap<String, String> = channels
            .iter()
            .map(|(key, channel)| (key.clone(), channel.name.clone()))
            .collect();
        let channels = channels.into_iter().map(|(_, mut channel)| {
            channel.fine = channel.fine.and_then(|key| names.get(&key).cloned());
            channel
        });
        channels.collect()
    }

    /// Fixed colours are only good for what cannot mix its own.
    fn prefer_mixing(&self, channels: &mut [(String, ChannelSpec)]) {
        let is_preset = |key: &str| self.presets.contains_key(key);
        let is_color =
            |channel: &ChannelSpec| matches!(channel.attribute, Some(AttributePath::Color(_)));
        if !channels
            .iter()
            .any(|(key, c)| is_color(c) && !is_preset(key))
        {
            return;
        }
        for (key, channel) in channels {
            if let Some(ranges) = self.presets.get(key) {
                channel.attribute = None;
                channel.wheel = None;
                channel.ranges.clone_from(ranges);
            }
        }
    }

    /// The keys of a mode's channels. Nothing for those that are not used.
    fn keys(&mut self, mode: &Mode) -> Vec<Option<String>> {
        let mut keys = Vec::new();
        for channel in &mode.channels {
            match channel {
                ModeChannel::Key(key) => keys.push(Some(key.clone())),
                ModeChannel::Unused(()) => keys.push(None),
                ModeChannel::Matrix {
                    repeat_for,
                    channel_order,
                    template_channels,
                } => {
                    let Some(matrix) = &self.matrix else {
                        self.notes
                            .add("Channels for pixels, as the fixture has none");
                        continue;
                    };
                    let pixels = matrix.repeat(repeat_for);
                    let resolve = |template: &Option<String>, pixel: &str| {
                        Some(template.as_ref()?.replace("$pixelKey", pixel))
                    };
                    // No mode has more than 512 channels.
                    let pixels = pixels.iter().take(513);
                    if channel_order == "perChannel" {
                        for template in template_channels.iter().take(513) {
                            let pixels = pixels.clone();
                            keys.extend(pixels.map(|pixel| resolve(template, pixel)));
                        }
                    } else {
                        for pixel in pixels {
                            let templates = template_channels.iter().take(513);
                            keys.extend(templates.map(|template| resolve(template, pixel)));
                        }
                    }
                }
            }
            if keys.len() > 513 {
                break;
            }
        }
        keys
    }

    /// Converts a channel of a mode. Its fine channel is a key.
    fn channel(&mut self, key: &str, used: &HashSet<&str>) -> ChannelSpec {
        if let Some((coarse, number)) = self.fine.get(key) {
            if *number > 0 && used.contains(&**coarse) {
                self.notes.add(format!(
                    "{key}: only 16 bits are used of channels with more"
                ));
            }
            let mut spec = draft::channel(key);
            spec.cell = self
                .channels
                .get(coarse)
                .and_then(|known| known.pixel)
                .and_then(|p| self.cell(p));
            return spec;
        }
        if let Some(switch) = self.switching.get(key) {
            return self.switching_channel(key, switch.usual.clone(), used);
        }
        let Some(known) = self.channels.get(key) else {
            self.notes
                .add(format!("{key}: what it does, as that is missing"));
            return draft::channel(key);
        };
        let pixel = known.pixel;
        let channel = known.channel.clone();
        let name = clean(channel.name.as_deref().unwrap_or(key));
        let resolution = channel.resolution();
        let mut categories = self.fixture.categories.iter();
        let mut context = Context {
            blows: categories.any(|name| matches!(&**name, "Hazer" | "Smoke" | "Fan")),
            physical: &self.physical,
            wheels: &mut self.wheels,
            notes: &mut self.notes,
        };
        let Converted {
            attribute,
            wheel,
            ranges,
            has_default,
            preset,
        } = capability::convert(&name, &channel.all_capabilities(), resolution, &mut context);
        if let Some(preset) = preset {
            self.presets.insert(key.into(), preset);
        }
        let mut spec = draft::channel(name);
        let first_fine = channel.fine_channel_aliases.first();
        spec.fine = first_fine
            .filter(|key| used.contains(key.as_str()))
            .cloned();
        let value = |value: &Option<Value>| value.as_ref().and_then(|v| resolution.value(v));
        spec.highlight = value(&channel.highlight_value);
        // The rest starts out as Iridian has it.
        if !has_default {
            spec.default = value(&channel.default_value).filter(|value| *value > 0);
        }
        spec.attribute = attribute;
        spec.wheel = wheel;
        spec.ranges = ranges;
        spec.cell = pixel.and_then(|pixel| self.cell(pixel));
        spec
    }

    fn switching_channel(
        &mut self,
        key: &str,
        usual: Option<String>,
        used: &HashSet<&str>,
    ) -> ChannelSpec {
        let switch = &self.switching[key];
        let (trigger, count) = (switch.trigger.clone(), switch.options.len());
        let mut spec = match &usual {
            // It could be one that switches again.
            Some(usual) if usual != key && !self.switching.contains_key(usual) => {
                self.channel(usual, used)
            }
            _ => draft::channel(key),
        };
        spec.name = key.into();
        if count > 1 || usual.is_none() {
            // Unless only raw() does, something else decides on what this is.
            let trigger_moves = self.channels.contains_key(&trigger)
                && self.channel(&trigger, used).attribute.is_some();
            if trigger_moves {
                spec.attribute = None;
                spec.wheel = None;
                spec.ranges.clear();
                spec.fine = None;
            }
            self.notes.add(format!(
                "{key}: only what it does as long as {trigger} is not changed"
            ));
        }
        spec
    }

    /// The cell that a pixel or a group is.
    fn cell(&mut self, pixel: matrix::Pixel) -> Option<usize> {
        let matrix = self.matrix.as_ref()?;
        if matrix.count() < 2 {
            return None;
        }
        match pixel {
            matrix::Pixel::One(index) => Some(index),
            matrix::Pixel::Group(group) if matrix.is_everything(group) => None,
            matrix::Pixel::Group(group) => {
                let known = self.groups.iter().position(|other| *other == group);
                let index = known.unwrap_or_else(|| {
                    self.groups.push(group);
                    self.groups.len() - 1
                });
                Some(matrix.count() + index)
            }
        }
    }
}

impl Channel {
    fn all_capabilities(&self) -> Vec<Map<String, Value>> {
        match &self.capability {
            Some(capability) => vec![capability.clone()],
            None => self.capabilities.clone(),
        }
    }

    fn resolution(&self) -> Resolution {
        let bytes = match self.dmx_value_resolution.as_deref() {
            Some("8bit") => 1,
            Some("16bit") => 2,
            Some("24bit") => 3,
            _ => 1 + self.fine_channel_aliases.len() as u32,
        };
        Resolution(bytes.min(4))
    }

    /// Replaces all keys.
    fn rename(mut self, name: &impl Fn(&str) -> String) -> Self {
        self.name = self.name.map(|text| name(&text));
        for alias in &mut self.fine_channel_aliases {
            *alias = name(alias);
        }
        for capability in &mut self.capabilities {
            if let Some(Value::Object(switches)) = capability.get_mut("switchChannels") {
                let renamed = std::mem::take(switches).into_iter().map(|(alias, target)| {
                    let target = match target {
                        Value::String(target) => Value::String(name(&target)),
                        target => target,
                    };
                    (name(&alias), target)
                });
                *switches = renamed.collect();
            }
        }
        self
    }
}

#[cfg(test)]
mod tests;
