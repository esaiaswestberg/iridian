//! A show that has been checked, ready for the engine.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, iter,
    sync::Arc,
};

use iridian_fixtures::{
    Attribute, AttributeValues, ChannelSpec, FixtureDefinition, Mapper, attributes,
};

use crate::{
    Location, Surfaces, UNIVERSE_SIZE, UniverseId,
    show::{
        Declarations, FixtureDeclaration, FixturePatch, GroupDeclaration, Target, Value, part_name,
    },
};

/// Something wrong with what a script declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub location: Option<Location>,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.location {
            Some(location) => write!(f, "{location}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fixture {
    pub id: String,
    /// For people.
    pub name: String,
    pub definition: Arc<FixtureDefinition>,
    pub mode: String,
    pub universe: UniverseId,
    /// The first channel, from 1.
    pub address: u16,
    /// Those of its mode.
    pub channels: Vec<ChannelSpec>,
    /// Itself, followed by its cells.
    pub parts: Vec<Part>,
    /// The position of its first part in the show.
    pub first_part: usize,
    /// In metres.
    pub position: [f64; 3],
    /// In degrees, around its own Y axis, then X, then Z.
    pub rotation: [f64; 3],
    pub tags: Vec<String>,
    pub declared_at: Option<Location>,
}

/// Something that has attributes: a fixture or one of its cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub cell: Option<usize>,
    /// How its attributes set its channels.
    pub mapper: Mapper,
}

impl Fixture {
    /// The last channel, from 1.
    pub fn end(&self) -> u16 {
        self.address + self.channels.len() as u16 - 1
    }
}

/// The values that top-level code has set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseLayer {
    /// The values of the attributes of each part of each fixture, in the order of the show.
    pub attributes: Vec<AttributeValues>,
    /// Channel values by index, from 0. These win over attributes.
    pub raw: BTreeMap<UniverseId, BTreeMap<usize, u8>>,
}

/// A show in which everything makes sense.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShowGraph {
    pub fixtures: Vec<Fixture>,
    pub groups: Vec<GroupDeclaration>,
    pub surfaces: Arc<Surfaces>,
    pub base: BaseLayer,
}

impl ShowGraph {
    /// Checks what a script declared. Reports as many problems as it can find.
    pub fn build(declarations: &Declarations) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        let mut fixtures: Vec<Fixture> = Vec::new();
        let mut parts = 0;
        for declaration in &declarations.fixtures {
            match check_fixture(declaration) {
                Ok(mut fixture) => {
                    if let Some(message) = conflict(&fixture, &fixtures) {
                        problems.push(Problem {
                            message,
                            location: fixture.declared_at.clone(),
                        });
                    }
                    fixture.first_part = parts;
                    parts += fixture.parts.len();
                    fixtures.push(fixture);
                }
                Err(message) => problems.push(Problem {
                    message,
                    location: declaration.declared_at.clone(),
                }),
            }
        }

        problems.extend(declarations.surfaces.check());

        let mut show = Self {
            base: BaseLayer {
                attributes: vec![AttributeValues::default(); parts],
                ..Default::default()
            },
            groups: declarations.groups.clone(),
            surfaces: Arc::new(declarations.surfaces.clone()),
            fixtures,
        };
        // Otherwise there would be follow-on errors about fixtures that could not be created.
        if problems.is_empty() {
            for write in &declarations.values {
                match show.resolve(&write.target) {
                    Ok(place) => show.base.set(place, write.value),
                    Err(message) => problems.push(Problem {
                        message,
                        location: write.written_at.clone(),
                    }),
                }
            }
        }
        if problems.is_empty() {
            Ok(show)
        } else {
            Err(problems)
        }
    }

    /// The fixture that owns a channel, and which of its channels it is. Both count from 0.
    pub fn owner(&self, universe: UniverseId, index: usize) -> Option<(&Fixture, usize)> {
        self.fixtures.iter().find_map(|fixture| {
            let first = usize::from(fixture.address) - 1;
            let channel = index.checked_sub(first)?;
            let owned = fixture.universe == universe && channel < fixture.channels.len();
            owned.then_some((fixture, channel))
        })
    }

    /// What is different from an earlier version of the show.
    pub fn changes_since(&self, earlier: &Self) -> GraphDiff {
        let by_id = |graph: &'_ Self| -> BTreeMap<String, usize> {
            let ids = graph.fixtures.iter().enumerate();
            ids.map(|(i, fixture)| (fixture.id.clone(), i)).collect()
        };
        let (old, new) = (by_id(earlier), by_id(self));
        let mut diff = GraphDiff::default();
        for (id, i) in &new {
            match old.get(id) {
                None => diff.added.push(id.clone()),
                Some(j) => {
                    let (a, b) = (&self.fixtures[*i], &earlier.fixtures[*j]);
                    let same = (a.universe, a.address, &a.channels)
                        == (b.universe, b.address, &b.channels);
                    if !same {
                        diff.repatched.push(id.clone());
                    }
                }
            }
        }
        let removed = old.keys().filter(|id| !new.contains_key(*id));
        diff.removed = removed.cloned().collect();
        diff
    }
}

/// How two versions of a show differ, by fixture id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Fixtures whose channels are different or somewhere else.
    pub repatched: Vec<String>,
}

impl fmt::Display for GraphDiff {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut separator = "";
        for (ids, what) in [
            (&self.added, "added"),
            (&self.removed, "removed"),
            (&self.repatched, "repatched"),
        ] {
            if !ids.is_empty() {
                let noun = if ids.len() == 1 {
                    "fixture"
                } else {
                    "fixtures"
                };
                write!(f, "{separator}{} {noun} {what}", ids.len())?;
                separator = ", ";
            }
        }
        Ok(())
    }
}

fn check_fixture(declaration: &FixtureDeclaration) -> Result<Fixture, String> {
    let FixtureDeclaration {
        id,
        patch,
        definition,
        ..
    } = declaration;
    if id.is_empty() {
        return Err("A fixture's id must not be empty".into());
    }
    let whole = |value: f64, max: f64| value.fract() == 0.0 && (1.0..=max).contains(&value);
    if !whole(patch.universe, u32::MAX.into()) {
        let universe = patch.universe;
        return Err(format!(
            "Fixture '{id}' has the universe {universe}, but universes are numbered from 1"
        ));
    }
    if !whole(patch.address, UNIVERSE_SIZE as f64) {
        let address = patch.address;
        return Err(format!(
            "Fixture '{id}' has the address {address}, but addresses go from 1 to 512"
        ));
    }
    let FixturePatch { mode, .. } = patch;
    let channels = definition.modes.get(mode).ok_or_else(|| {
        let modes: Vec<_> = definition.modes.keys().map(String::as_str).collect();
        format!(
            "Fixture '{id}' has no mode '{mode}'. {} has: {}",
            definition.name,
            modes.join(", ")
        )
    })?;
    let last = patch.address as usize + channels.len() - 1;
    if last > UNIVERSE_SIZE {
        return Err(format!(
            "Fixture '{id}' does not fit: its {} channels would end at {last}, past 512",
            channels.len()
        ));
    }
    let cells: BTreeSet<_> = channels.iter().filter_map(|c| c.cell).collect();
    let cells = iter::once(None).chain(cells.into_iter().map(Some));
    Ok(Fixture {
        id: id.clone(),
        universe: UniverseId::new(patch.universe as u32).map_err(|e| e.to_string())?,
        address: patch.address as u16,
        name: patch.name.clone(),
        position: patch.position,
        rotation: patch.rotation,
        tags: patch.tags.clone(),
        definition: definition.clone(),
        mode: mode.clone(),
        channels: channels.clone(),
        parts: cells
            .map(|cell| Part {
                cell,
                mapper: Mapper::new(definition, channels, patch.options, cell),
            })
            .collect(),
        first_part: 0,
        declared_at: declaration.declared_at.clone(),
    })
}

/// Describes why a fixture cannot exist along with the others.
fn conflict(fixture: &Fixture, others: &[Fixture]) -> Option<String> {
    let at = |other: &Fixture| match &other.declared_at {
        Some(location) => format!(", at {location}"),
        None => String::new(),
    };
    let id = &fixture.id;
    if let Some(other) = others.iter().find(|other| other.id == *id) {
        let at = at(other);
        return Some(format!("There is already a fixture with the id '{id}'{at}"));
    }
    let other = others.iter().find(|other| {
        other.universe == fixture.universe
            && other.address <= fixture.end()
            && fixture.address <= other.end()
    })?;
    let channels = |fixture: &Fixture| match (fixture.address, fixture.end()) {
        (first, last) if first == last => format!("channel {first}"),
        (first, last) => format!("channels {first}–{last}"),
    };
    Some(format!(
        "Fixture '{id}' ({}) overlaps '{}' ({}) in universe {}{}",
        channels(fixture),
        other.id,
        channels(other),
        fixture.universe,
        at(other)
    ))
}

impl ShowGraph {
    /// Finds what a target stands for.
    pub fn resolve(&self, target: &Target) -> Result<Place, String> {
        let find = |id: &String| {
            let position = self.fixtures.iter().position(|fixture| fixture.id == *id);
            position.ok_or_else(|| format!("There is no fixture with the id '{id}'"))
        };
        let (universe, channel) = match target {
            Target::Attribute {
                fixture,
                cell,
                attribute,
            } => {
                let found = &self.fixtures[find(fixture)?];
                let part = found.parts.iter().position(|part| part.cell == *cell);
                let has = attributes(&found.channels, *cell).contains(attribute);
                return match part {
                    Some(part) if has => Ok(Place::Attribute(found.first_part + part, *attribute)),
                    _ => Err(format!(
                        "Fixture '{}' has no {attribute}",
                        part_name(fixture, *cell)
                    )),
                };
            }
            Target::FixtureChannel { fixture, channel } => {
                let fixture = &self.fixtures[find(fixture)?];
                let count = fixture.channels.len();
                if !(1..=count).contains(&(*channel as usize)) {
                    return Err(format!(
                        "Fixture '{}' has no channel {channel}, only 1 to {count}",
                        fixture.id
                    ));
                }
                let first = u32::from(fixture.address);
                (fixture.universe, first + channel - 1)
            }
            Target::UniverseChannel { universe, channel } => {
                let universe = UniverseId::new(*universe).map_err(|e| e.to_string())?;
                (universe, *channel)
            }
        };
        if !(1..=UNIVERSE_SIZE).contains(&(channel as usize)) {
            return Err(format!("Channel {channel} does not exist, only 1 to 512"));
        }
        Ok(Place::Channel(universe, channel as usize - 1))
    }
}

/// Where a value goes in a show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// An attribute of the part of a fixture at a position in the show.
    Attribute(usize, Attribute),
    /// A channel by its index, from 0.
    Channel(UniverseId, usize),
}

impl BaseLayer {
    fn set(&mut self, place: Place, value: Value) {
        match (place, value) {
            (Place::Attribute(part, attribute), Value::Attribute(value)) => {
                self.attributes[part].set(attribute, value);
            }
            (Place::Channel(universe, index), Value::Channel(value)) => {
                self.raw.entry(universe).or_default().insert(index, value);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use iridian_fixtures::AttributeValue;

    use super::*;
    use crate::show::Write;

    fn location(line: u32) -> Option<Location> {
        Some(Location {
            file: "src/rig.ts".into(),
            line,
            column: 1,
        })
    }

    /// A dimmer with a number of channels that do nothing.
    fn definition(channels: usize) -> Arc<FixtureDefinition> {
        let dimmer = r#"{ "name": "Channel 0", "attribute": "dimmer" }"#.to_string();
        let rest = (1..channels).map(|i| format!(r#"{{ "name": "Channel {i}" }}"#));
        let channels: Vec<_> = std::iter::once(dimmer).chain(rest).collect();
        let json = format!(
            r#"{{ "name": "Test", "manufacturer": "Test", "shape": "other", "modes": {{ "only": [{}] }} }}"#,
            channels.join(", ")
        );
        Arc::new(FixtureDefinition::from_json(&json).unwrap())
    }

    /// Fixtures from their id, universe, address and number of channels.
    fn declare(fixtures: &[(&str, f64, f64, usize)]) -> Declarations {
        let fixtures = fixtures.iter().enumerate();
        let fixtures = fixtures.map(
            |(i, &(id, universe, address, channels))| FixtureDeclaration {
                id: id.into(),
                definition: definition(channels),
                patch: FixturePatch {
                    universe,
                    address,
                    mode: "only".into(),
                    ..Default::default()
                },
                declared_at: location(i as u32 + 1),
            },
        );
        Declarations {
            fixtures: fixtures.collect(),
            ..Default::default()
        }
    }

    fn graph(fixtures: &[(&str, f64, f64, usize)]) -> ShowGraph {
        ShowGraph::build(&declare(fixtures)).unwrap()
    }

    fn problems(declarations: &Declarations) -> Vec<String> {
        let problems = ShowGraph::build(declarations).unwrap_err();
        problems.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn problems_have_locations_and_are_reported_together() {
        let declarations = declare(&[
            ("a", 1.0, 1.0, 4),
            ("a", 2.0, 1.0, 1),
            ("b", 1.0, 4.0, 2),
            ("c", 0.0, 1.0, 1),
            ("d", 1.5, 1.0, 1),
            ("e", 1.0, 513.0, 1),
            ("f", 1.0, 510.0, 4),
            ("", 1.0, 100.0, 1),
            ("g", 1.0, f64::NAN, 1),
        ]);
        assert_eq!(
            problems(&declarations),
            [
                "src/rig.ts:2:1: There is already a fixture with the id 'a', at src/rig.ts:1:1",
                "src/rig.ts:3:1: Fixture 'b' (channels 4–5) overlaps 'a' (channels 1–4) in universe 1, at src/rig.ts:1:1",
                "src/rig.ts:4:1: Fixture 'c' has the universe 0, but universes are numbered from 1",
                "src/rig.ts:5:1: Fixture 'd' has the universe 1.5, but universes are numbered from 1",
                "src/rig.ts:6:1: Fixture 'e' has the address 513, but addresses go from 1 to 512",
                "src/rig.ts:7:1: Fixture 'f' does not fit: its 4 channels would end at 513, past 512",
                "src/rig.ts:8:1: A fixture's id must not be empty",
                "src/rig.ts:9:1: Fixture 'g' has the address NaN, but addresses go from 1 to 512",
            ]
        );
    }

    #[test]
    fn neighbours_do_not_overlap() {
        let graph = graph(&[
            ("a", 1.0, 1.0, 4),
            ("b", 1.0, 5.0, 508),
            ("c", 2.0, 1.0, 512),
        ]);
        let universe = UniverseId::new(1).unwrap();
        let owner = |index| {
            graph
                .owner(universe, index)
                .map(|(f, i)| (f.id.as_str(), i))
        };
        assert_eq!(owner(3), Some(("a", 3)));
        assert_eq!(owner(4), Some(("b", 0)));
        assert_eq!(owner(511), Some(("b", 507)));
        assert_eq!(graph.owner(UniverseId::new(3).unwrap(), 0), None);
    }

    #[test]
    fn values_are_resolved_to_fixtures_and_channels() {
        let mut declarations = declare(&[("a", 1.0, 10.0, 2)]);
        let write = |target, value| Write {
            target,
            value,
            written_at: location(9),
        };
        let attribute = |fixture: &str, attribute: &str| Target::Attribute {
            fixture: fixture.into(),
            cell: None,
            attribute: attribute.parse().unwrap(),
        };
        let raw = |channel| Target::FixtureChannel {
            fixture: "a".into(),
            channel,
        };
        let channel = |channel| Target::UniverseChannel {
            universe: 5,
            channel,
        };
        let level = Value::Attribute(AttributeValue::Scalar(0.5));
        declarations.values = vec![
            write(attribute("a", "dimmer"), level),
            write(raw(2), Value::Channel(100)),
            write(channel(512), Value::Channel(255)),
            write(channel(1), Value::Channel(0)),
        ];
        let base = ShowGraph::build(&declarations).unwrap().base;
        assert_eq!(
            base.attributes[0].get(Attribute::Dimmer),
            Some(AttributeValue::Scalar(0.5))
        );
        let universe = |id| &base.raw[&UniverseId::new(id).unwrap()];
        assert_eq!(*universe(1), BTreeMap::from([(10, 100)]));
        assert_eq!(*universe(5), BTreeMap::from([(0, 0), (511, 255)]));

        declarations.values = vec![
            write(attribute("a", "pan"), level),
            write(attribute("x", "dimmer"), level),
            write(raw(3), Value::Channel(0)),
            write(channel(513), Value::Channel(0)),
        ];
        assert_eq!(
            problems(&declarations),
            [
                "src/rig.ts:9:1: Fixture 'a' has no pan",
                "src/rig.ts:9:1: There is no fixture with the id 'x'",
                "src/rig.ts:9:1: Fixture 'a' has no channel 3, only 1 to 2",
                "src/rig.ts:9:1: Channel 513 does not exist, only 1 to 512",
            ]
        );
    }

    #[test]
    fn versions_of_a_show_are_compared_by_id() {
        let old = graph(&[("a", 1.0, 1.0, 1), ("b", 1.0, 2.0, 1), ("c", 1.0, 3.0, 1)]);
        let new = graph(&[("d", 1.0, 9.0, 1), ("b", 1.0, 5.0, 1), ("c", 1.0, 3.0, 1)]);
        let diff = new.changes_since(&old);
        assert_eq!(
            diff.to_string(),
            "1 fixture added, 1 fixture removed, 1 fixture repatched"
        );
        assert_eq!(
            (&*diff.added, &*diff.removed),
            (&["d".into()][..], &["a".into()][..])
        );
        assert_eq!(new.changes_since(&new), GraphDiff::default());
    }
}
