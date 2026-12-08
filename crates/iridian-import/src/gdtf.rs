//! GDTF, see <https://github.com/mvrdevelopment/spec/blob/main/gdtf-spec.md>.

mod body;
mod channel;
mod geometry;

use std::collections::{BTreeMap, HashMap, HashSet};

use iridian_fixtures::{
    AttributePath, CellLayout, ChannelSpec, ColorChannel, Emitter, EmitterKind, HexColor, Physical,
    Shape, WheelSlot,
};

use crate::{
    draft::{self, Draft, Notes, UNUSED, clean, positive, rounded, unique},
    import::{Import, ImportError, Library},
    xml::Element,
    zip::Zip,
};
use channel::{Channel, Wheels};
use geometry::{Geometries, Place, Tree, Vector};

/// The description in a file can be this large.
const MAX_DESCRIPTION: usize = 30_000_000;
/// More than any fixture has, and few enough that a file cannot take up all memory.
const MAX_MODES: usize = 256;
/// How many channels there can be in all modes, with those that are repeated.
const MAX_CHANNELS: usize = 20_000;
/// How many there can be in a mode. Only those with up to 512 can be used.
const MAX_IN_MODE: usize = 1024;

/// Converts a fixture.
pub fn convert(bytes: &[u8]) -> Result<Import, ImportError> {
    let zip = Zip::new(bytes).map_err(ImportError::Damaged)?;
    let description = zip
        .read("description.xml", MAX_DESCRIPTION)
        .map_err(ImportError::Damaged)?;
    let root = Element::parse(&description).map_err(ImportError::Damaged)?;
    let fixture = root
        .child("FixtureType")
        .filter(|_| root.name == "GDTF")
        .ok_or_else(|| ImportError::Damaged("it describes no fixture".into()))?;
    let mut converter = Converter::new(fixture);
    let list = fixture.child("DMXModes");
    let modes: Vec<_> = list.iter().flat_map(|list| list.all("DMXMode")).collect();
    if modes.len() > MAX_MODES {
        converter.notes.add("All but the first 256 modes");
    }
    let modes: Vec<_> = modes.into_iter().take(MAX_MODES).map(Mode::new).collect();
    let mut converted = Vec::new();
    for mode in &modes {
        converted.push((mode.name.to_owned(), converter.mode(mode)));
    }
    // The one that shows most of it.
    let largest = modes.iter().max_by_key(|mode| mode.channels.len());
    let tree = largest.map(|mode| converter.tree(mode));
    let turns = |path| {
        let mut channels = converted.iter().flat_map(|(_, channels)| channels);
        channels.any(|channel: &ChannelSpec| channel.attribute == Some(path))
    };
    let shape = shape(
        turns(AttributePath::Pan),
        turns(AttributePath::Tilt),
        turns(AttributePath::Fog),
        &converter,
    );
    let body = tree.as_ref().and_then(|tree| {
        let body = body::assemble(&zip, fixture, tree);
        body.unwrap_or_else(|problem| {
            converter.notes.add(format!("Its 3D model: {problem}"));
            None
        })
    });
    let mut physical = std::mem::take(&mut converter.physical);
    if physical.beam_angle.is_none() {
        let angle = tree.as_ref().and_then(Tree::beam_angle);
        physical.beam_angle = angle.map(iridian_fixtures::BeamAngle::Fixed);
    }
    let mut model = None;
    if let Some(body) = body {
        physical.dimensions = body.size;
        for problem in body.problems {
            converter.notes.add(format!("Its 3D model: {problem}"));
        }
        model = body.file;
    }
    let attribute = |name| fixture.attribute(name).unwrap_or_default();
    let name = [attribute("LongName"), attribute("Name")]
        .into_iter()
        .find(|name| !name.trim().is_empty());
    let name = match attribute("Name").trim() {
        "" => name.unwrap_or_default(),
        name => name,
    };
    let mut import = Draft {
        library: Library::Gdtf,
        name: name.into(),
        manufacturer: attribute("Manufacturer").into(),
        shape,
        physical,
        wheels: converter.wheels.definitions(),
        cells: converter.cells(),
        modes: converted,
        origin: vec!["From a GDTF file.".into()],
        notes: converter.notes,
    }
    .finish()?;
    if let Some(model) = model {
        import.set_model(model)?;
    }
    Ok(import)
}

fn shape(pan: bool, tilt: bool, fog: bool, converter: &Converter) -> Shape {
    let named = |words: &[&str]| words.iter().any(|word| converter.name.contains(word));
    match (pan, tilt) {
        _ if fog => match named(&["haz"]) {
            true => Shape::Hazer,
            false => Shape::Smoke,
        },
        (true, true) if named(&["scan"]) => Shape::Scanner,
        (true, true) => Shape::MovingHead,
        _ if named(&["strobe"]) => Shape::Strobe,
        _ if named(&["blinder"]) => Shape::Blinder,
        _ if converter.places.len() > 1 || named(&["bar", "tube", "batten"]) => Shape::Bar,
        _ if named(&["dimmer"]) => Shape::Dimmer,
        _ => Shape::Par,
    }
}

struct Mode<'a> {
    name: &'a str,
    geometry: &'a str,
    channels: Vec<&'a Element>,
}

impl<'a> Mode<'a> {
    fn new(mode: &'a Element) -> Self {
        let channels = mode.child("DMXChannels");
        Self {
            name: mode.attribute("Name").unwrap_or_default(),
            geometry: mode.attribute("Geometry").unwrap_or_default(),
            channels: channels.iter().flat_map(|c| c.all("DMXChannel")).collect(),
        }
    }
}

struct Converter<'a> {
    /// In lower case, to look for words.
    name: String,
    geometries: Geometries<'a>,
    wheels: Wheels<'a>,
    emitters: HashMap<&'a str, &'a Element>,
    physical: Physical,
    /// Where cells are. Modes may share them.
    places: Vec<(Key, [f64; 3])>,
    notes: Notes,
    /// How many channels there have been.
    count: usize,
}

/// Where a cell is in millimetres, and how many there have been in the same place.
type Key = ([i64; 3], usize);

/// A channel somewhere in a fixture.
struct Instance<'c> {
    channel: &'c Channel<'c>,
    /// In the tree.
    place: usize,
    /// Which of the fixture's start addresses it is counted from.
    part: i64,
    /// Where its bytes are, from 1.
    addresses: Vec<usize>,
}

impl<'a> Converter<'a> {
    fn new(fixture: &'a Element) -> Self {
        let name = fixture.attribute("Name").unwrap_or_default();
        let physical = fixture.child("PhysicalDescriptions");
        let emitters = physical.and_then(|physical| physical.child("Emitters"));
        let emitters = emitters.iter().flat_map(|list| list.all("Emitter"));
        let emitters = emitters.filter_map(|e| Some((e.attribute("Name")?, e)));
        let properties = physical.and_then(|physical| physical.child("Properties"));
        let weight = properties.and_then(|properties| properties.child("Weight"));
        let weight = weight.and_then(|weight| weight.number("Value"));
        Self {
            name: name.to_lowercase(),
            geometries: Geometries::new(fixture),
            wheels: Wheels::new(fixture),
            emitters: emitters.collect(),
            physical: Physical {
                weight: weight.filter(positive).map(rounded),
                ..Physical::default()
            },
            places: vec![],
            notes: Notes::default(),
            count: 0,
        }
    }

    /// The parts of the fixture in a mode.
    fn tree(&self, mode: &Mode) -> Tree<'a> {
        // What turns, if there is only one of them.
        let axis = |attribute: &str| {
            let mut found = mode.channels.iter().filter(|channel| {
                let logical = channel.child("LogicalChannel");
                logical.is_some_and(|l| l.attribute("Attribute") == Some(attribute))
            });
            match (found.next(), found.next()) {
                (Some(channel), None) => channel.attribute("Geometry"),
                _ => None,
            }
        };
        self.geometries
            .tree(mode.geometry, axis("Pan"), axis("Tilt"))
    }

    fn mode(&mut self, mode: &Mode) -> Vec<ChannelSpec> {
        let mut tree = self.tree(mode);
        if tree.places.is_empty() {
            tree.places.push(Place::default());
        }
        if let Some(note) = tree.off_axis() {
            self.notes.add(note);
        }
        let mut channels = Vec::new();
        for element in &mode.channels {
            let channel = Channel::new(element, &mode.channels, &self.wheels, &mut self.notes);
            if let Some(channel) = channel {
                self.learn(&channel);
                channels.push(channel);
            }
        }
        let mut instances = Vec::new();
        for channel in &channels {
            let found = tree.places.iter().enumerate();
            let mut found: Vec<_> = found
                .filter(|(_, place)| place.is(channel.geometry))
                .collect();
            if found.is_empty() {
                self.notes.add(format!(
                    "{}: which part of the fixture it is for",
                    channel.spec.name
                ));
                found.push((0, &tree.places[0]));
            }
            for (i, place) in found {
                if self.count >= MAX_CHANNELS || instances.len() >= MAX_IN_MODE {
                    self.notes.add("Some channels, as there are too many");
                    break;
                }
                self.count += 1;
                let (part, offset) = place.address(channel.part);
                let addresses = channel.offsets.iter().map(|o| o + offset);
                instances.push(Instance {
                    channel,
                    place: i,
                    part,
                    addresses: addresses.collect(),
                });
            }
        }
        let cells = self.cells_of(&tree, &instances);
        self.lay_out(&tree, instances, &cells)
    }

    /// Finds out about the whole fixture from a channel.
    fn learn(&mut self, channel: &Channel) {
        let physical = &mut self.physical;
        let range = |range: &mut Option<f64>| {
            if range.is_none() {
                // Files that do not know say that it is 1.
                *range = channel.angle.filter(|angle| *angle > 1.0).map(rounded);
            }
        };
        match channel.spec.attribute {
            Some(AttributePath::Pan) => range(&mut physical.pan_range),
            Some(AttributePath::Tilt) => range(&mut physical.tilt_range),
            Some(AttributePath::Zoom) if physical.beam_angle.is_none() => {
                physical.beam_angle = channel.zoom;
            }
            Some(AttributePath::Color(ColorChannel::Emitter(kind))) => {
                let emitter = channel.emitter.and_then(|name| self.emitters.get(name));
                let emitter = emitter.and_then(|element| emitter_of(kind, element));
                if let Some(emitter) = emitter {
                    physical.emitters.entry(kind).or_insert(emitter);
                }
            }
            _ => {}
        }
    }

    /// The cell for each place that is one. These are the places that have channels which others have, too.
    fn cells_of(&mut self, tree: &Tree, instances: &[Instance]) -> HashMap<usize, usize> {
        let mut places: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for Instance { channel, place, .. } in instances {
            let turns = [AttributePath::Pan, AttributePath::Tilt];
            if let Some(attribute) = channel.spec.attribute.filter(|a| !turns.contains(a)) {
                let places = places.entry(attribute.to_string()).or_default();
                if !places.contains(place) {
                    places.push(*place);
                }
            }
        }
        let mut cells = Vec::new();
        for places in places.values() {
            // What is also for the parts of a part is for all of them.
            let inner = places.iter().filter(|place| {
                let within = |other: &&usize| other != place && tree.is_in(**other, **place);
                !places.iter().any(|other| within(&other))
            });
            let inner: Vec<_> = inner.copied().collect();
            if inner.len() > 1 {
                cells.extend(inner);
            }
        }
        // In the order of their addresses.
        let first = |place: &usize| {
            let own = instances.iter().filter(|i| tree.is_in(i.place, *place));
            own.map(|i| (i.part, i.addresses.first().copied())).min()
        };
        cells.sort_by_cached_key(|place| (first(place), *place));
        cells.dedup();
        let mut unique = HashSet::new();
        cells.retain(|place| unique.insert(*place));
        let mut seen: HashMap<[i64; 3], usize> = HashMap::new();
        let mut result = HashMap::new();
        for place in cells {
            let [x, _, z] = tree.light_of(place);
            // How far down does not matter, as the light is the same.
            let position = [x, 0.0, z];
            let place_in = position.map(|n| (n * 1000.0).round() as i64);
            let number = seen.entry(place_in).or_default();
            let key = (place_in, *number);
            *number += 1;
            let known = self.places.iter().position(|(other, _)| *other == key);
            let cell = known.unwrap_or_else(|| {
                let position = place_in.map(|n| n as f64 / 1000.0);
                self.places.push((key, position));
                self.places.len() - 1
            });
            result.insert(place, cell);
        }
        result
    }

    /// The channels of a mode, in order.
    fn lay_out(
        &mut self,
        tree: &Tree,
        instances: Vec<Instance>,
        cells: &HashMap<usize, usize>,
    ) -> Vec<ChannelSpec> {
        let numbers: HashMap<usize, usize> = {
            let mut sorted: Vec<_> = cells.values().copied().collect();
            sorted.sort_unstable();
            let numbers = sorted.into_iter().enumerate();
            numbers.map(|(i, cell)| (cell, i + 1)).collect()
        };
        // Those that are counted from another start address come after the others.
        let mut sizes: BTreeMap<i64, usize> = BTreeMap::new();
        for instance in &instances {
            let size = sizes.entry(instance.part).or_default();
            *size = instance.addresses.iter().fold(*size, |a, b| a.max(*b));
        }
        if sizes.len() > 1 {
            self.notes.add(
                "That some channels can have their own start address. They come after the others",
            );
        }
        let start = |part: i64| -> usize { sizes.range(..part).map(|(_, size)| size).sum() };
        let total: usize = sizes.values().sum();
        // One more is enough to notice that there are too many.
        let total = total.min(513);
        let mut channels: Vec<Option<ChannelSpec>> = vec![None; total];
        let mut used = HashSet::new();
        for instance in &instances {
            let spec = &instance.channel.spec;
            let cell = tree.cell_of(instance.place, cells);
            let name = match cell.and_then(|cell| numbers.get(&cell)) {
                Some(number) => format!("{} {number}", spec.name),
                None => spec.name.clone(),
            };
            let name = unique(&name, &mut used);
            let start = start(instance.part);
            let slot = |address: &usize| (start + address).checked_sub(1);
            let mut slots = instance.addresses.iter().map(slot);
            let Some(slot) = slots.next().flatten() else {
                continue;
            };
            let taken = |channels: &[Option<ChannelSpec>], slot: usize| {
                channels.get(slot).is_none_or(|channel| channel.is_some())
            };
            if taken(&channels, slot) {
                self.notes
                    .add(format!("{name}: another one has the same address"));
                continue;
            }
            let mut fine = None;
            for (slot, word) in slots.zip(["fine", "finer", "finest"]) {
                let Some(slot) = slot.filter(|slot| !taken(&channels, *slot)) else {
                    continue;
                };
                let name = unique(&format!("{name} {word}"), &mut used);
                if word == "fine" {
                    fine = Some(name.clone());
                } else {
                    let of = &spec.name;
                    self.notes.add(format!("{of}: only 16 bits of it are used"));
                }
                channels[slot] = Some(draft::channel(name));
            }
            channels[slot] = Some(ChannelSpec {
                name,
                cell,
                fine: fine.filter(|_| spec.attribute.is_some()),
                ..spec.clone()
            });
        }
        let channels = channels.into_iter().enumerate();
        let channels = channels.map(|(i, channel)| {
            channel.unwrap_or_else(|| draft::channel(format!("{UNUSED} {}", i + 1)))
        });
        channels.collect()
    }

    fn cells(&self) -> Option<CellLayout> {
        if self.places.is_empty() {
            return None;
        }
        let positions = self.places.iter().map(|(_, position)| *position);
        Some(CellLayout::Positions {
            positions: positions.collect(),
        })
    }
}

/// The exact colour of a light source.
fn emitter_of(kind: EmitterKind, element: &Element) -> Option<Emitter> {
    // Files that do not know say that it is white.
    const UNKNOWN: [f64; 2] = [0.3127, 0.329];
    let (xy, _) = cie(element.attribute("Color")?)?;
    let is_unknown = (0..2).all(|i| (xy[i] - UNKNOWN[i]).abs() < 0.001);
    if kind == EmitterKind::Uv || (is_unknown && !kind.is_white()) {
        return None;
    }
    Some(Emitter {
        wavelength: None,
        xy: Some(xy.map(rounded)),
        luminance: None,
    })
}

/// A colour in CIE 1931, and how much light there is, from 0 to 100.
fn cie(text: &str) -> Option<([f64; 2], f64)> {
    // Some programs write other commas.
    let mut numbers = text.split(',').map(|n| n.trim().parse::<f64>().ok());
    let mut next = || numbers.next().flatten().filter(|n| n.is_finite());
    let (x, y, luminance) = (next()?, next()?, next()?);
    let valid = x >= 0.0 && y > 0.0 && x + y <= 1.0;
    valid.then_some(([x, y], luminance))
}

/// What a colour looks like.
fn hex(([x, y], _): ([f64; 2], f64)) -> HexColor {
    let (big_x, big_z) = (x / y, (1.0 - x - y) / y);
    let rgb = [
        3.2406 * big_x - 1.5372 - 0.4986 * big_z,
        -0.9689 * big_x + 1.8758 + 0.0415 * big_z,
        0.0557 * big_x - 0.2040 + 1.0570 * big_z,
    ];
    let most = rgb.into_iter().fold(0.0, f64::max).max(1e-6);
    HexColor(rgb.map(|n| {
        let n = (n / most).clamp(0.0, 1.0);
        let n = match n <= 0.003_130_8 {
            true => n * 12.92,
            false => 1.055 * n.powf(1.0 / 2.4) - 0.055,
        };
        (n * 255.0).round() as u8
    }))
}

/// The slots of a wheel.
fn slots_of(wheel: &Element) -> Vec<WheelSlot> {
    let mut used = HashSet::new();
    let slots = wheel.all("Slot").enumerate().map(|(i, slot)| {
        let name = match clean(slot.attribute("Name").unwrap_or_default()) {
            name if name.is_empty() => format!("{}", i + 1),
            name => name,
        };
        let color = slot.attribute("Color").and_then(cie).map(hex);
        WheelSlot {
            name: unique(&name, &mut used),
            color,
        }
    });
    slots.collect()
}

#[cfg(test)]
mod tests;
