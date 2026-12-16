//! A show that has been checked, ready for the engine.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt, iter,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

use iridian_fixtures::{
    Attribute, AttributeKind, AttributeValue, AttributeValues, BeamAngle, ChannelSpec, Color,
    FixtureDefinition, Mapper, Slot, Strobe, attributes,
};

use crate::{
    Location, StageElement, Surfaces, UNIVERSE_SIZE, UniverseId,
    layer::{BUILT_IN, Layer, LayerDeclaration, PROGRAMMER},
    playback::PlaybackCommand,
    show::{
        Command, CueStackDeclaration, CueTiming, Declarations, EffectDeclaration,
        FixtureDeclaration, FixturePatch, GroupDeclaration, Owner, Target, Value, part_name,
    },
    timeline::{EventDeclaration, Timeline, TimelineEvent},
    transport::{
        Marker, MarkerDeclaration, SongTimes, TempoDeclaration, TimeInput, TimeMap, Track, Tracks,
        TransportConfig,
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
    /// What its attributes are if nothing sets them.
    pub initial: AttributeValues,
}

impl Fixture {
    /// The last channel, from 1.
    pub fn end(&self) -> u16 {
        self.address + self.channels.len() as u16 - 1
    }
}

/// A value that code has set while it was loading.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedWrite {
    /// The number of the target among all of the script's.
    pub number: usize,
    pub place: Place,
    pub value: Value,
}

/// An effect of a show.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: Arc<str>,
    /// The position of its layer.
    pub layer: usize,
    /// How long it takes to fade, in seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    /// The numbers of parameters. See [`EffectDeclaration`].
    pub size: usize,
    pub speed: usize,
    pub bpm: usize,
    pub keep: bool,
    /// Whether it is a part of the timeline, and not one that people know of.
    pub hidden: bool,
}

/// A cue stack of a show.
#[derive(Clone, Debug, PartialEq)]
pub struct CueStack {
    pub name: Arc<str>,
    /// The position of its layer.
    pub layer: usize,
    pub tracking: bool,
    pub cues: Vec<Cue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub name: Arc<str>,
    pub timing: CueTiming,
    /// What happens on GO.
    pub actions: Vec<PlaybackCommand>,
    /// Everything that is set in this cue, also by earlier ones. These are positions of writes.
    pub state: BTreeMap<(usize, Attribute), usize>,
}

/// Tells shows apart that are otherwise the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphId(u64);

impl GraphId {
    fn new() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Relaxed))
    }

    /// Counts up from 0.
    pub fn number(self) -> u64 {
        self.0
    }
}

/// A show in which everything makes sense.
#[derive(Clone, Debug)]
pub struct ShowGraph {
    pub id: GraphId,
    /// Whether there is code for it, and not just nothing yet.
    pub from_code: bool,
    pub fixtures: Vec<Fixture>,
    /// The positions of fixtures, by their ids.
    by_id: HashMap<String, usize>,
    /// The position of the fixture that each part belongs to.
    fixture_of_part: Vec<usize>,
    /// How many parts all fixtures have.
    pub parts: usize,
    pub groups: Vec<GroupDeclaration>,
    pub stage: Vec<StageElement>,
    pub surfaces: Arc<Surfaces>,
    /// From the lowest to the highest.
    pub layers: Vec<Layer>,
    pub effects: Vec<Effect>,
    pub cue_stacks: Vec<CueStack>,
    pub transport: TransportConfig,
    /// What points in time refer to.
    pub time: TimeMap,
    pub timeline: Timeline,
    pub tracks: Tracks,
    /// What the engine was told while the code loaded.
    pub initial: Vec<PlaybackCommand>,
    pub writes: Vec<PlacedWrite>,
}

impl Default for ShowGraph {
    /// An empty show.
    fn default() -> Self {
        Self {
            from_code: false,
            ..Self::build(&Declarations::default()).expect("nothing can be wrong with it")
        }
    }
}

impl ShowGraph {
    /// Checks what a script declared. Reports as many problems as it can find.
    pub fn build(declarations: &Declarations) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        let mut fixtures: Vec<Fixture> = Vec::new();
        let mut parts = 0;
        let mut by_id = HashMap::new();
        let mut by_universe: HashMap<UniverseId, Vec<usize>> = HashMap::new();
        let mut fixture_of_part = Vec::new();
        for declaration in &declarations.fixtures {
            match check_fixture(declaration) {
                Ok(mut fixture) => {
                    let same_id = by_id.get(&fixture.id).map(|i| &fixtures[*i]);
                    let nearby = by_universe.entry(fixture.universe).or_default();
                    let others = nearby.iter().map(|i| &fixtures[*i]);
                    if let Some(message) = conflict(&fixture, same_id, others) {
                        problems.push(Problem {
                            message,
                            location: fixture.declared_at.clone(),
                        });
                    }
                    fixture.first_part = parts;
                    parts += fixture.parts.len();
                    let position = fixtures.len();
                    nearby.push(position);
                    by_id.entry(fixture.id.clone()).or_insert(position);
                    fixture_of_part.resize(parts, position);
                    fixtures.push(fixture);
                }
                Err(message) => problems.push(Problem {
                    message,
                    location: declaration.declared_at.clone(),
                }),
            }
        }

        problems.extend(declarations.surfaces.check());

        let layers = check_layers(&declarations.layers, &mut problems);
        let effects = check_effects(&declarations.effects, &layers, &mut problems);
        let cue_stacks = check_stacks(&declarations.cue_stacks, &layers, &mut problems);
        let (time, tracks) = check_time(declarations, &mut problems);
        let timeline = check_events(declarations, &time, &effects, &mut problems);
        let initial = declarations.commands.iter();
        let initial = initial.filter_map(|command| match command {
            Command::Playback { command, .. } => Some(command.clone()),
            _ => None,
        });
        let mut show = Self {
            id: GraphId::new(),
            from_code: true,
            parts,
            layers,
            effects,
            cue_stacks,
            transport: declarations.transport.clone(),
            time,
            timeline,
            tracks,
            initial: initial.collect(),
            writes: Vec::new(),
            groups: declarations.groups.clone(),
            stage: declarations.stage.clone(),
            surfaces: Arc::new(declarations.surfaces.clone()),
            fixtures,
            by_id,
            fixture_of_part,
        };
        // Otherwise there would be follow-on errors about fixtures that could not be created.
        if problems.is_empty() {
            for write in &declarations.values {
                match show.resolve(&write.target) {
                    Ok(place) => show.writes.push(PlacedWrite {
                        number: write.number,
                        place,
                        value: write.value.clone(),
                    }),
                    Err(message) => problems.push(Problem {
                        message,
                        location: write.written_at.clone(),
                    }),
                }
            }
            show.fill_cues(&declarations.cue_stacks);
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

    /// A part of a fixture, by its position among those of all.
    pub fn part(&self, index: usize) -> &Part {
        let fixture = &self.fixtures[self.fixture_of_part[index]];
        &fixture.parts[index - fixture.first_part]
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
                initial: initial_values(definition, channels, cell),
            })
            .collect(),
        first_part: 0,
        declared_at: declaration.declared_at.clone(),
    })
}

/// What the attributes of a part of a fixture are if nothing sets them. This matches what `Mapper` does
/// then, unless the definition has other values for its channels.
fn initial_values(
    definition: &FixtureDefinition,
    channels: &[ChannelSpec],
    cell: Option<usize>,
) -> AttributeValues {
    let mut values = AttributeValues::default();
    for attribute in attributes(channels, cell) {
        let value = match attribute.kind() {
            AttributeKind::Scalar => AttributeValue::Scalar(match attribute {
                // Cells are lit if the fixture has a dimmer of its own.
                Attribute::Dimmer
                    if cell.is_some() && attributes(channels, None).contains(&attribute) =>
                {
                    1.0
                }
                Attribute::Zoom => match definition.physical.beam_angle {
                    Some(BeamAngle::Zoom([narrow, _]) | BeamAngle::Fixed(narrow)) => narrow as f32,
                    None => 0.0,
                },
                _ => 0.0,
            }),
            AttributeKind::Angle => AttributeValue::Angle(0.0),
            AttributeKind::Color => AttributeValue::Color(Color::WHITE),
            AttributeKind::Strobe => AttributeValue::Strobe(Strobe::Open),
            AttributeKind::Slot => AttributeValue::Slot(Slot {
                index: 0,
                shake: None,
            }),
            AttributeKind::Action => AttributeValue::Action(None),
        };
        values.set(attribute, value);
    }
    values
}

/// All layers, from the lowest to the highest. Those with the same priority are in the order of the
/// code.
fn check_layers(declarations: &[LayerDeclaration], problems: &mut Vec<Problem>) -> Vec<Layer> {
    let mut layers: Vec<_> = BUILT_IN
        .iter()
        .filter(|(name, _)| declarations.iter().all(|layer| layer.name != *name))
        .map(|(name, priority)| Layer::built_in(name, *priority))
        .chain([Layer::programmer()])
        .collect();
    for declaration in declarations {
        let LayerDeclaration { name, priority, .. } = declaration;
        let message = if name == PROGRAMMER {
            format!("The layer '{name}' is built in, so it cannot be changed")
        } else if layers.iter().any(|layer| layer.name == *name) {
            format!("There is already a layer named '{name}'")
        } else {
            layers.push(Layer {
                name: name.clone(),
                priority: *priority,
                blend: declaration.blend,
                attributes: declaration.attributes.clone(),
                level: Some(declaration.level),
            });
            continue;
        };
        problems.push(Problem {
            message,
            location: declaration.declared_at.clone(),
        });
    }
    layers.sort_by(|a, b| a.priority.total_cmp(&b.priority));
    layers
}

fn check_effects(
    declarations: &[EffectDeclaration],
    layers: &[Layer],
    problems: &mut Vec<Problem>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    for declaration in declarations {
        match layer_for_code(layers, &declaration.layer) {
            Ok(layer) => effects.push(Effect {
                name: declaration.name.as_str().into(),
                layer,
                fade_in: declaration.fade_in,
                fade_out: declaration.fade_out,
                size: declaration.size,
                speed: declaration.speed,
                bpm: declaration.bpm,
                keep: declaration.keep,
                hidden: declaration.hidden,
            }),
            Err(message) => problems.push(Problem {
                message,
                location: declaration.declared_at.clone(),
            }),
        }
    }
    effects
}

fn check_stacks(
    declarations: &[CueStackDeclaration],
    layers: &[Layer],
    problems: &mut Vec<Problem>,
) -> Vec<CueStack> {
    let mut stacks = Vec::new();
    for declaration in declarations {
        let cues = declaration.cues.iter().map(|cue| Cue {
            name: cue.timing.name.as_str().into(),
            timing: cue.timing.clone(),
            actions: cue.actions.clone(),
            state: BTreeMap::new(),
        });
        match layer_for_code(layers, &declaration.layer) {
            Ok(layer) => stacks.push(CueStack {
                name: declaration.name.as_str().into(),
                layer,
                tracking: declaration.tracking,
                cues: cues.collect(),
            }),
            Err(message) => problems.push(Problem {
                message,
                location: declaration.declared_at.clone(),
            }),
        }
    }
    stacks
}

/// Markers, the tempo map and tracks, which can refer to each other, and songs.
fn check_time(declarations: &Declarations, problems: &mut Vec<Problem>) -> (TimeMap, Tracks) {
    let mut map = TimeMap {
        rate: declarations.transport.frame_rate,
        ..TimeMap::default()
    };
    map.tempo.beats_per_bar = declarations.transport.beats_per_bar;
    let marker = |declaration: &MarkerDeclaration, map: &TimeMap| {
        declaration.time.resolve(map).map(|time| Marker {
            name: declaration.name.clone(),
            time,
            declared_at: declaration.declared_at.clone(),
        })
    };
    // Tempos can be at markers, and markers can be in bars.
    let known = declarations.markers.iter();
    let known = known.filter_map(|declaration| marker(declaration, &map).ok());
    map.markers = known.collect();
    for TempoDeclaration {
        at,
        bpm,
        declared_at,
    } in &declarations.tempo_map
    {
        let last = map.tempo.changes.last().map(|change| change.time);
        let problem = match at.resolve(&map) {
            Ok(time) if last.is_some_and(|last| time <= last) => {
                "The tempos of a tempo map have to be in order".into()
            }
            Ok(time) => {
                map.tempo.push(time, *bpm);
                continue;
            }
            Err(message) => message,
        };
        problems.push(Problem {
            message: problem,
            location: declared_at.clone(),
        });
    }
    // Tracks can start at markers, and markers can be in songs.
    let known = declarations.markers.iter();
    map.markers = known
        .filter_map(|declaration| marker(declaration, &map).ok())
        .collect();
    let CheckedTracks { tracks, songs } = check_tracks(declarations, &map, problems);
    map.songs = songs;
    map.markers.clear();
    for declaration in &declarations.markers {
        match marker(declaration, &map) {
            Ok(marker) => map.markers.push(marker),
            Err(message) => problems.push(Problem {
                message,
                location: declaration.declared_at.clone(),
            }),
        }
    }
    (map, tracks)
}

fn check_events(
    declarations: &Declarations,
    map: &TimeMap,
    effects: &[Effect],
    problems: &mut Vec<Problem>,
) -> Timeline {
    let check = |event: &EventDeclaration| -> Result<TimelineEvent, String> {
        let time = event.time.resolve(map)?;
        let end = event.end.as_ref().map(|end| end.resolve(map)).transpose()?;
        if end.is_some_and(|end| end <= time) {
            return Err("between() has to end after it starts".into());
        }
        let position = |name: &String| effects.iter().position(|e| *e.name == **name);
        Ok(TimelineEvent {
            time,
            end,
            chase: event.chase,
            name: event.name.as_str().into(),
            effects: event.actions.effects.iter().filter_map(position).collect(),
            actions: event.actions.clone(),
            declared_at: event.declared_at.clone(),
        })
    };
    let mut events = Vec::new();
    for event in &declarations.events {
        match check(event) {
            Ok(event) => events.push(event),
            Err(message) => problems.push(Problem {
                message,
                location: event.declared_at.clone(),
            }),
        }
    }
    Timeline::new(events)
}

/// Tracks, and the songs among them.
struct CheckedTracks {
    tracks: Tracks,
    songs: Vec<SongTimes>,
}

fn check_tracks(
    declarations: &Declarations,
    map: &TimeMap,
    problems: &mut Vec<Problem>,
) -> CheckedTracks {
    let mut tracks = Tracks::default();
    let mut songs = Vec::new();
    for declaration in &declarations.tracks {
        let result = match &declaration.start {
            TimeInput::Song { .. } | TimeInput::Section { .. } => {
                Err("A track cannot start at a point in a song".to_string())
            }
            start => start.resolve(map),
        };
        let result = result.and_then(|start| match (&tracks.output, &declaration.output) {
            (Some(one), Some(other)) if one != other => Err(format!(
                "All tracks have to be played with the same output, but one is for '{one}' and one for '{other}'"
            )),
            _ => Ok(start),
        });
        match result {
            Ok(start) => {
                tracks.output = tracks.output.or_else(|| declaration.output.clone());
                tracks.tracks.push(Track {
                    file: declaration.file.clone(),
                    start,
                    declared_at: declaration.declared_at.clone(),
                });
                if let Some(analysis) = &declaration.analysis {
                    songs.push(SongTimes {
                        file: declaration.file.clone(),
                        start,
                        analysis: analysis.clone(),
                    });
                }
            }
            Err(message) => problems.push(Problem {
                message,
                location: declaration.declared_at.clone(),
            }),
        }
    }
    let starts = tracks
        .tracks
        .iter()
        .map(|track| (track.file.as_str().into(), track.start));
    tracks.starts = starts.collect();
    CheckedTracks { tracks, songs }
}

/// The position of a layer that code can set values in.
fn layer_for_code(layers: &[Layer], name: &str) -> Result<usize, String> {
    if name == PROGRAMMER {
        return Err(format!(
            "The layer '{name}' is only for what is set by hand"
        ));
    }
    find_layer(layers, name)
}

/// The position of a layer.
fn find_layer(layers: &[Layer], name: &str) -> Result<usize, String> {
    let position = layers.iter().position(|layer| layer.name == name);
    position.ok_or_else(|| format!("There is no layer '{name}'. Make one with layer('{name}')"))
}

/// Why a fixture cannot be there. `others` are those in its universe.
fn conflict<'a>(
    fixture: &Fixture,
    same_id: Option<&Fixture>,
    mut others: impl Iterator<Item = &'a Fixture>,
) -> Option<String> {
    let at = |other: &Fixture| match &other.declared_at {
        Some(location) => format!(", at {location}"),
        None => String::new(),
    };
    let id = &fixture.id;
    if let Some(other) = same_id {
        let at = at(other);
        return Some(format!("There is already a fixture with the id '{id}'{at}"));
    }
    let other =
        others.find(|other| other.address <= fixture.end() && fixture.address <= other.end())?;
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
            let position = self.by_id.get(id).copied();
            position.ok_or_else(|| format!("There is no fixture with the id '{id}'"))
        };
        let (universe, channel) = match target {
            Target::Parameter { number, .. } => return Ok(Place::Parameter(*number)),
            Target::Attribute {
                owner,
                fixture,
                cell,
                attribute,
            } => {
                let (layer, source) = match owner {
                    Owner::Layer { name } => {
                        let layer = layer_for_code(&self.layers, name)?;
                        (layer, PlaceOwner::Layer(layer))
                    }
                    Owner::Effect { name } => {
                        let mut effects = self.effects.iter();
                        let effect = effects.position(|effect| *effect.name == **name);
                        let effect =
                            effect.ok_or_else(|| format!("There is no effect '{name}'"))?;
                        (self.effects[effect].layer, PlaceOwner::Effect(effect))
                    }
                    Owner::Cue { stack, cue } => {
                        let missing = || format!("There is no cue '{cue}' in '{stack}'");
                        let mut stacks = self.cue_stacks.iter();
                        let stack = stacks.position(|other| *other.name == **stack);
                        let stack = stack.ok_or_else(missing)?;
                        let found = &self.cue_stacks[stack];
                        let position = found.cues.iter().position(|other| *other.name == **cue);
                        let cue = position.ok_or_else(missing)?;
                        (found.layer, PlaceOwner::Cue { stack, cue })
                    }
                };
                if let Some(only) = &self.layers[layer].attributes
                    && !only.contains(attribute)
                {
                    let name = &self.layers[layer].name;
                    return Err(format!("The layer '{name}' is not for {attribute}"));
                }
                let found = &self.fixtures[find(fixture)?];
                let part = found.parts.iter().position(|part| part.cell == *cell);
                let has = |part: &usize| found.parts[*part].initial.get(*attribute).is_some();
                return match part.filter(has) {
                    Some(part) => Ok(Place::Attribute {
                        owner: source,
                        part: found.first_part + part,
                        attribute: *attribute,
                    }),
                    None => Err(format!(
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

    /// Finds out what is set in each cue.
    fn fill_cues(&mut self, declarations: &[CueStackDeclaration]) {
        let mut states: Vec<Vec<BTreeMap<_, _>>> = self
            .cue_stacks
            .iter()
            .map(|stack| vec![BTreeMap::new(); stack.cues.len()])
            .collect();
        for (i, write) in self.writes.iter().enumerate() {
            if let Place::Attribute {
                owner: PlaceOwner::Cue { stack, cue },
                part,
                attribute,
            } = write.place
            {
                states[stack][cue].insert((part, attribute), i);
            }
        }
        for ((i, declaration), states) in declarations.iter().enumerate().zip(states) {
            let mut before = BTreeMap::new();
            for ((j, cue), own) in declaration.cues.iter().enumerate().zip(states) {
                if cue.timing.release || !declaration.tracking {
                    before.clear();
                }
                for target in &cue.releases {
                    if let Ok(Place::Attribute {
                        part, attribute, ..
                    }) = self.resolve(target)
                    {
                        before.remove(&(part, attribute));
                    }
                }
                before.extend(own);
                self.cue_stacks[i].cues[j].state = before.clone();
            }
        }
    }

    /// The position of a layer.
    pub fn layer(&self, name: &str) -> Result<usize, String> {
        find_layer(&self.layers, name)
    }
}

/// What sets an attribute, by its position in the show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceOwner {
    /// Code that writes to a layer.
    Layer(usize),
    Effect(usize),
    /// A cue of a stack.
    Cue {
        stack: usize,
        cue: usize,
    },
}

/// Where a value goes in a show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Attribute {
        owner: PlaceOwner,
        /// The position of the part among those of all fixtures.
        part: usize,
        attribute: Attribute,
    },
    /// A channel by its index, from 0.
    Channel(UniverseId, usize),
    /// A parameter by its number.
    Parameter(usize),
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
            number: 7,
            target,
            value,
            written_at: location(9),
        };
        let attribute = |fixture: &str, attribute: &str| Target::Attribute {
            owner: Owner::default(),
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
            write(attribute("a", "dimmer"), level.clone()),
            write(raw(2), Value::Channel(100)),
            write(channel(512), Value::Channel(255)),
            write(channel(1), Value::Channel(0)),
        ];
        let show = ShowGraph::build(&declarations).unwrap();
        let places: Vec<_> = show.writes.iter().map(|w| (w.number, w.place)).collect();
        let channel_of = |universe, index| {
            let universe = UniverseId::new(universe).unwrap();
            (7, Place::Channel(universe, index))
        };
        let base = Place::Attribute {
            owner: PlaceOwner::Layer(0),
            part: 0,
            attribute: Attribute::Dimmer,
        };
        assert_eq!(
            places,
            [
                (7, base),
                channel_of(1, 10),
                channel_of(5, 511),
                channel_of(5, 0)
            ]
        );

        declarations.values = vec![
            write(attribute("a", "pan"), level.clone()),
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
    fn layers_are_sorted_by_priority() {
        let layer = |name: &str, priority, line| LayerDeclaration {
            name: name.into(),
            priority,
            blend: None,
            attributes: Some(vec![Attribute::Dimmer]),
            level: 1,
            declared_at: location(line),
        };
        let mut declarations = declare(&[("a", 1.0, 1.0, 1)]);
        declarations.layers = vec![
            layer("top", 50.0, 1),
            layer("fx", -1.0, 2),
            layer("also", 0.0, 3),
        ];
        let show = ShowGraph::build(&declarations).unwrap();
        let names: Vec<_> = show.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["fx", "base", "also", "cues", "top", "programmer"]);

        let target = |layer: &str, attribute| Target::Attribute {
            owner: Owner::Layer { name: layer.into() },
            fixture: "a".into(),
            cell: None,
            attribute,
        };
        assert_eq!(
            show.resolve(&target("top", Attribute::Dimmer)),
            Ok(Place::Attribute {
                owner: PlaceOwner::Layer(4),
                part: 0,
                attribute: Attribute::Dimmer
            })
        );
        assert_eq!(
            show.resolve(&target("top", Attribute::Pan)).unwrap_err(),
            "The layer 'top' is not for pan"
        );
        assert_eq!(
            show.resolve(&target("none", Attribute::Dimmer))
                .unwrap_err(),
            "There is no layer 'none'. Make one with layer('none')"
        );
        declarations.layers = vec![
            layer("x", 1.0, 1),
            layer("x", 2.0, 2),
            layer("programmer", 3.0, 3),
        ];
        assert_eq!(
            problems(&declarations),
            [
                "src/rig.ts:2:1: There is already a layer named 'x'",
                "src/rig.ts:3:1: The layer 'programmer' is built in, so it cannot be changed",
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
