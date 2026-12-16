//! Turns a show into channel values.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use iridian_core::{
    Fixture, Frame, Place, ShowGraph, Slots, UniverseId,
    generator::{Clocks, Now, Scope},
    graph::{GraphId, PlaceOwner},
    layer::{self, Merge, PROGRAMMER},
    playback::{Applied, Moment, PlaybackCommand},
    show::{GRAND_MASTER, Setting, TEMPO, Value},
    transport::{AudioSample, ClockSample, TempoSample, TempoSource, TransportStatus},
};
use iridian_fixtures::{Attribute, AttributeValue, AttributeValues};

use crate::{
    Tick, Universes,
    chase::{self, Beats},
    playback::{Playback, Source, SourceKind},
    tempo::Tempo,
    timeline::TimelineState,
    transport::{Step, Transport},
};

/// Values that replace those that the show was loaded with.
pub type Overlay = Vec<OverlayValue>;

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayValue {
    /// The number of the target among all of the script's.
    pub number: usize,
    pub place: Place,
    pub setting: Setting,
}

/// What a frame was made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sent {
    /// The values of each part of each fixture.
    pub attributes: Vec<AttributeValues>,
    /// What has been written to raw channels, by their indices. The last one of a channel wins.
    pub raw: Vec<(UniverseId, usize, u8)>,
    /// Whether it was replaced by zeros.
    pub blackout: bool,
}

/// The positions of a show's values, sorted by what they are for. Going through all of them in every frame
/// takes long in large shows.
#[derive(Default)]
struct Sorted {
    show: Option<GraphId>,
    /// Those of attributes that each layer and then each effect has.
    buckets: Vec<Vec<usize>>,
    raw: Vec<usize>,
    parameters: Vec<usize>,
}

impl Sorted {
    fn new(show: &ShowGraph) -> Self {
        let mut sorted = Self {
            show: Some(show.id),
            buckets: vec![Vec::new(); show.layers.len() + show.effects.len()],
            ..Self::default()
        };
        for (i, write) in show.writes.iter().enumerate() {
            match write.place {
                Place::Channel(..) => sorted.raw.push(i),
                Place::Parameter(_) => sorted.parameters.push(i),
                Place::Attribute { .. } => {
                    if let Some(bucket) = bucket(show, write.place) {
                        sorted.buckets[bucket].push(i);
                    }
                }
            }
        }
        sorted
    }

    fn is_of(&self, show: &ShowGraph) -> bool {
        self.show == Some(show.id)
    }
}

/// Where a value belongs among those of each layer and then each effect.
fn bucket(show: &ShowGraph, place: Place) -> Option<usize> {
    match place {
        Place::Attribute { owner, .. } => match owner {
            PlaceOwner::Layer(layer) => Some(layer),
            PlaceOwner::Effect(effect) => Some(show.layers.len() + effect),
            // These are looked up when they are needed.
            PlaceOwner::Cue { .. } => None,
        },
        Place::Channel(..) | Place::Parameter(_) => None,
    }
}

/// Whether a target has a value in the overlay.
fn is_replaced(replaced: &[Option<usize>], target: usize) -> bool {
    matches!(replaced.get(target), Some(Some(_)))
}

/// How many commands can follow from a single one.
const MOST_COMMANDS: usize = 1000;

/// How often what is no longer used is forgotten, in frames.
const FORGET_INTERVAL: u64 = 1000;

/// Computes frames. Remembers which universes have been in use.
#[derive(Default)]
pub struct Renderer {
    universes: Universes,
    blackout: bool,
    tempo: Tempo,
    transport: Transport,
    link_peers: u64,
    timeline: TimelineState,
    /// The last tempo that was in its parameter.
    declared_bpm: Option<f32>,
    applied: Applied,
    clocks: Clocks,
    playback: Playback,
    /// How many frames there have been.
    frames: u64,
    /// What each fixture was last told to do, and when, by its id.
    actions: HashMap<String, (String, Duration)>,
    // The rest is for a single frame. It is kept to avoid allocating it for every one.
    /// Of each part of each fixture.
    attributes: Vec<AttributeValues>,
    raw: Vec<(UniverseId, usize, u8)>,
    /// How far each attribute of each part has been merged.
    merges: Vec<[Merge; Attribute::ALL.len()]>,
    /// The position of a target's value in the overlay, by its number.
    replaced: Vec<Option<usize>>,
    parameters: Vec<Option<AttributeValue>>,
    /// The positions in the overlay of the values that each layer and then each effect has.
    buckets: Vec<Vec<usize>>,
    sources: Vec<Source>,
    /// Whether each effect is a part of the timeline that is running.
    running: Vec<bool>,
    sorted: Sorted,
    cue_values: Vec<((usize, Attribute), (AttributeValue, f32))>,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// While on, every channel is zero.
    pub fn set_blackout(&mut self, on: bool) {
        self.blackout = on;
    }

    /// What the last frame was made of. This can only be taken once, and `sent` is used for the next
    /// frame, as copying it takes long in large shows.
    pub fn take_sent(&mut self, sent: &mut Sent) {
        std::mem::swap(&mut sent.attributes, &mut self.attributes);
        std::mem::swap(&mut sent.raw, &mut self.raw);
        sent.blackout = self.blackout;
    }

    /// Follows a command, as of a time. `from` is which one it is, if it is from code.
    pub fn execute(
        &mut self,
        show: &ShowGraph,
        command: &PlaybackCommand,
        from: Option<Applied>,
        time: Duration,
    ) {
        self.adopt(show);
        self.follow(show, vec![command.clone()], time.as_secs_f64());
        // Code that is already replaced can still be running.
        if let Some(from) = from
            && from.generation >= self.applied.generation
        {
            self.applied = from;
        }
    }

    fn adopt(&mut self, show: &ShowGraph) {
        self.playback.adopt(show);
        self.transport.adopt(show);
        if show.from_code {
            self.tempo.declare(show.transport.tempo_source);
        }
    }

    /// A clock has said where it is, at a time in seconds.
    pub fn receive_clock(&mut self, at: f64, sample: &ClockSample) {
        self.transport.receive(at, sample);
    }

    /// How many other apps there are that use Ableton Link.
    pub fn set_link_peers(&mut self, peers: u64) {
        self.link_peers = peers;
    }

    /// Audio says what is heard, at a time in seconds.
    pub fn receive_audio(&mut self, at: f64, sample: &AudioSample) {
        self.transport.receive_audio(at, sample);
    }

    /// Whether audio can be played, so that the transport can wait for it.
    pub fn set_audio_available(&mut self, available: bool) {
        self.transport.set_audio_available(available);
    }

    /// A source of the tempo has said what it is, at a time in seconds.
    pub fn receive_tempo(&mut self, at: f64, sample: &TempoSample) {
        if sample.source == self.tempo.source() && sample.bpm.is_finite() {
            let beat = match sample.source {
                // It only knows where in the beat it is.
                TempoSource::Audio => sample.beat.map(|phase| {
                    let beat = self.tempo.beat(at);
                    phase + (beat - phase).round()
                }),
                _ => sample.beat,
            };
            self.tempo.lock(at, sample.bpm, beat);
        }
    }

    /// Follows commands, and those that follow from them.
    fn follow(&mut self, show: &ShowGraph, commands: Vec<PlaybackCommand>, time: f64) {
        let mut queue = VecDeque::from(commands);
        // Cues can make each other go, without end.
        for _ in 0..MOST_COMMANDS {
            match queue.pop_front() {
                None => return,
                Some(PlaybackCommand::Bpm { bpm }) => self.tempo.set_bpm(bpm, time),
                Some(PlaybackCommand::TempoSource { source }) => self.tempo.set_source(source),
                Some(PlaybackCommand::Tap { at }) => self.tempo.tap(at),
                Some(PlaybackCommand::Restore(saved)) => {
                    self.tempo.set_source(saved.tempo_source);
                    if saved.bpm.is_finite() && saved.bpm > 0.0 {
                        self.tempo.set_bpm(saved.bpm, time);
                        // It may have been changed since then.
                        self.declared_bpm = saved.declared_bpm;
                    }
                    self.transport.restore(&saved, time);
                    self.playback.restore(show, &saved, time);
                }
                Some(command) if self.transport.execute(&command, time) => {}
                Some(command) => {
                    if let PlaybackCommand::ReleaseAll { .. } = command {
                        self.timeline.release(self.transport.position());
                    }
                    queue.extend(self.playback.execute(show, &command, time));
                }
            }
        }
    }

    /// Has everything happen that the timeline says.
    fn follow_timeline(&mut self, show: &ShowGraph, step: Step, time: f64) {
        // When the transport was at its zero.
        let origin = time - step.to;
        if step.jumped {
            self.timeline.jump(step.from);
            let beats = Beats {
                anchor: (step.to, self.tempo.beat(time)),
                per_second: self.tempo.bpm() / 60.0,
            };
            let points = TimelineState::before(show, step.from);
            let found = chase::find(show, points, step.from, beats);
            self.playback.locate(show, &found, origin, time);
            if let Some(bpm) = found.bpm {
                self.tempo.set_bpm(bpm, time);
            }
        }
        for (at, commands) in self.timeline.play(show, step) {
            if !commands.is_empty() {
                self.follow(show, commands.to_vec(), origin + at);
            }
        }
        self.running.clear();
        self.running.resize(show.effects.len(), false);
        let running = &mut self.running;
        self.timeline
            .running(show, step.to, |effect| running[effect] = true);
        self.playback.run_hidden(show, &self.running);
    }

    /// What is known of a time.
    pub fn moment(&self, show: &ShowGraph, time: Duration) -> Moment {
        Moment {
            time,
            beat: self.tempo.beat(time.as_secs_f64()),
            bpm: self.tempo.bpm(),
            tempo_source: self.tempo.source(),
            link_peers: self.link_peers,
            declared_bpm: self.declared_bpm,
            applied: self.applied,
            playback: Arc::new(self.playback.status(show, time)),
            transport: TransportStatus {
                fired: self.timeline.fired,
                recent: self.timeline.recent.clone(),
                tracks: show.tracks.starts.clone(),
                ..self.transport.status(time.as_secs_f64())
            },
        }
    }

    pub fn render(&mut self, show: &ShowGraph, overlay: &[OverlayValue], tick: Tick) -> Frame {
        self.universes.clear();
        self.adopt(show);
        self.prepare(show, overlay);
        self.follow_tempo(tick);
        self.frames += 1;
        let time = tick.time.as_secs_f64();
        let step = self.transport.step(time);
        self.follow_tempo_map(show, step, time);
        self.follow_timeline(show, step, time);
        let now = Now {
            frame: self.frames,
            time,
            beat: self.tempo.beat(time),
        };
        let actions = self.playback.follow(show, now, self.tempo.bpm());
        self.follow(show, actions, time);
        let parameters = &self.parameters;
        self.playback
            .advance(show, now, self.tempo.bpm(), |n| number(parameters, n));
        for index in 0..show.layers.len() {
            self.merge_layer(show, overlay, index, now);
            if show.layers[index].name == PROGRAMMER {
                self.merge_programmer(show, index);
            }
        }
        let master = self.parameter(GRAND_MASTER).unwrap_or(1.0).clamp(0.0, 1.0);
        // Those next to each other are usually in the same universe.
        for fixtures in show.fixtures.chunk_by(|a, b| a.universe == b.universe) {
            let universe: &mut Slots = self.universes.slots_mut(fixtures[0].universe, tick);
            for fixture in fixtures {
                let values = &mut self.attributes[fixture.first_part..][..fixture.parts.len()];
                let has_dimmer = fixture.parts[0].initial.get(Attribute::Dimmer).is_some();
                layer::apply_master(values, has_dimmer, master);
                trigger(&mut self.actions, fixture, &mut values[0], tick);
                let first = usize::from(fixture.address) - 1;
                let slots = &mut universe[first..first + fixture.channels.len()];
                for (part, values) in fixture.parts.iter().zip(values) {
                    part.mapper.map(values, slots);
                }
            }
        }
        self.raw.clear();
        for write in self.sorted.raw.iter().map(|i| &show.writes[*i]) {
            if !is_replaced(&self.replaced, write.number)
                && let (Place::Channel(universe, index), Value::Channel(value)) =
                    (write.place, &write.value)
            {
                self.raw.push((universe, index, *value));
            }
        }
        for OverlayValue { place, setting, .. } in overlay {
            if let (Place::Channel(universe, index), Value::Channel(value)) =
                (place, &setting.value)
            {
                self.raw.push((*universe, *index, *value));
            }
        }
        for (universe, index, value) in &self.raw {
            self.universes.slots_mut(*universe, tick)[*index] = *value;
        }
        if self.blackout {
            // After the rest, so that new universes are sent too.
            self.universes.clear();
        }
        if self.frames.is_multiple_of(FORGET_INTERVAL) {
            self.clocks.retain(self.frames.saturating_sub(1));
        }
        self.universes.publish(tick)
    }

    /// Gets ready to merge the layers of a frame.
    fn prepare(&mut self, show: &ShowGraph, overlay: &[OverlayValue]) {
        if !self.sorted.is_of(show) {
            self.sorted = Sorted::new(show);
        }
        self.attributes
            .resize_with(show.parts, AttributeValues::default);
        for values in &mut self.attributes {
            values.clear();
        }
        self.merges.clear();
        self.merges.resize(show.parts, Default::default());
        self.replaced.clear();
        self.parameters.clear();
        for (i, value) in overlay.iter().enumerate() {
            if self.replaced.len() <= value.number {
                self.replaced.resize(value.number + 1, None);
            }
            self.replaced[value.number] = Some(i);
        }
        let written = self.sorted.parameters.iter().map(|i| &show.writes[*i]);
        let written = written.map(|write| (write.place, &write.value));
        let live = overlay
            .iter()
            .map(|value| (value.place, &value.setting.value));
        for (place, value) in written.chain(live) {
            if let Place::Parameter(number) = place
                && let Value::Attribute(value) = value
            {
                if self.parameters.len() <= number {
                    self.parameters.resize(number + 1, None);
                }
                self.parameters[number] = Some(*value);
            }
        }
        self.fill_buckets(show, overlay);
    }

    /// Sorts the values of attributes in the overlay by what sets them.
    fn fill_buckets(&mut self, show: &ShowGraph, overlay: &[OverlayValue]) {
        for bucket in &mut self.buckets {
            bucket.clear();
        }
        self.buckets
            .resize_with(show.layers.len() + show.effects.len(), Vec::new);
        for (i, value) in overlay.iter().enumerate() {
            // It may be for another version of the show.
            if let Some(bucket) = bucket(show, value.place)
                && let Some(bucket) = self.buckets.get_mut(bucket)
            {
                bucket.push(i);
            }
        }
    }

    /// Uses the tempo in its parameter, if that has changed. One that was tapped or the like stays until
    /// then, even if the code is loaded again.
    fn follow_tempo(&mut self, tick: Tick) {
        if let Some(bpm) = self.parameter(TEMPO)
            && self.declared_bpm != Some(bpm)
        {
            self.declared_bpm = Some(bpm);
            self.tempo.set_bpm(bpm.into(), tick.time.as_secs_f64());
        }
    }

    /// Uses the tempo that the timeline says.
    fn follow_tempo_map(&mut self, show: &ShowGraph, step: Step, time: f64) {
        self.tempo.check(time);
        let map = &show.time.tempo;
        if self.tempo.source() == TempoSource::Timeline {
            match map.bpm(step.to) {
                // While nothing plays, beats go on by themselves.
                Some(bpm) => {
                    let beat = map.beat(step.to).filter(|_| step.playing);
                    self.tempo.lock(time, bpm, beat);
                }
                None => self.tempo.unlock(),
            }
        }
    }

    /// The position of a target's value in the overlay.
    fn replacement(&self, target: usize) -> Option<usize> {
        self.replaced.get(target).copied().flatten()
    }

    fn parameter(&self, number: usize) -> Option<f32> {
        self::number(&self.parameters, number)
    }

    /// Puts what is in a layer on top of those below.
    fn merge_layer(&mut self, show: &ShowGraph, overlay: &[OverlayValue], layer: usize, now: Now) {
        let level = show.layers[layer].level;
        let level = level.and_then(|number| self.parameter(number));
        let level = level.unwrap_or(1.0);
        if level <= 0.0 {
            return;
        }
        self.merge_values(show, overlay, layer, layer, level, now, now.time);
        let mut sources = std::mem::take(&mut self.sources);
        let parameter = |number| self.parameter(number);
        self.playback
            .sources(show, layer, now, parameter, &mut sources);
        for source in &sources {
            let weight = source.weight * level;
            let bucket = match source.kind {
                SourceKind::Effect(effect) => show.layers.len() + effect,
                SourceKind::Stack(stack) => {
                    self.merge_stack(show, overlay, stack, layer, weight, now);
                    continue;
                }
            };
            self.merge_values(show, overlay, bucket, layer, weight, source.now, now.time);
        }
        self.sources = sources;
    }

    /// Puts what is set by hand on top of the layers below.
    fn merge_programmer(&mut self, show: &ShowGraph, layer: usize) {
        let values = std::mem::take(&mut self.playback.programmed);
        for (part, attribute, value) in &values {
            self.merge(show, layer, *part, *attribute, *value, 1.0);
        }
        self.playback.programmed = values;
    }

    /// Puts the values of a cue stack on top of those below.
    fn merge_stack(
        &mut self,
        show: &ShowGraph,
        overlay: &[OverlayValue],
        stack: usize,
        layer: usize,
        level: f32,
        now: Now,
    ) {
        let mut stacks = std::mem::take(&mut self.playback.stacks);
        let mut values = std::mem::take(&mut self.cue_values);
        let value = |i: usize| {
            let write = &show.writes[i];
            let value = match self.replacement(write.number) {
                Some(i) => &overlay[i].setting.value,
                None => &write.value,
            };
            self.evaluate(value, now)
        };
        stacks[stack].advance(now.time, value, &mut values);
        for ((part, attribute), (value, weight)) in &values {
            self.merge(show, layer, *part, *attribute, *value, weight * level);
        }
        self.cue_values = values;
        self.playback.stacks = stacks;
    }

    /// Puts the values in a bucket on top of those below. `now` is for generators.
    #[allow(clippy::too_many_arguments)]
    fn merge_values(
        &mut self,
        show: &ShowGraph,
        overlay: &[OverlayValue],
        bucket: usize,
        layer: usize,
        level: f32,
        now: Now,
        time: f64,
    ) {
        let merge = |renderer: &mut Self, place, value, weight: f32| {
            if let Place::Attribute {
                part, attribute, ..
            } = place
                && let Some(value) = renderer.evaluate(value, now)
            {
                renderer.merge(show, layer, part, attribute, value, weight * level);
            }
        };
        let written = std::mem::take(&mut self.sorted.buckets[bucket]);
        for write in written.iter().map(|i| &show.writes[*i]) {
            if !is_replaced(&self.replaced, write.number) {
                merge(self, write.place, &write.value, 1.0);
            }
        }
        self.sorted.buckets[bucket] = written;
        let live = std::mem::take(&mut self.buckets[bucket]);
        for OverlayValue { place, setting, .. } in live.iter().map(|i| &overlay[*i]) {
            merge(self, *place, &setting.value, setting.weight(time));
        }
        self.buckets[bucket] = live;
    }

    /// The value that a generator has now, or the value itself.
    fn evaluate(&mut self, value: &Value, now: Now) -> Option<AttributeValue> {
        match value {
            Value::Attribute(value) => Some(*value),
            Value::Generated(generated) => generated.value(&mut Scope {
                now,
                parameters: &self.parameters,
                clocks: &mut self.clocks,
            }),
            Value::Channel(_) => None,
        }
    }

    /// Puts a value on top of those below.
    fn merge(
        &mut self,
        show: &ShowGraph,
        layer: usize,
        part: usize,
        attribute: Attribute,
        value: AttributeValue,
        weight: f32,
    ) {
        if part >= self.attributes.len() || value.kind() != attribute.kind() {
            return;
        }
        let blend = show.layers[layer].blend(attribute);
        let initial = || show.part(part).initial.get(attribute).unwrap_or(value);
        let below = self.attributes[part].get(attribute);
        let merge = &mut self.merges[part][attribute as usize];
        if let Some(mut result) = merge.apply(blend, below, initial, value, weight) {
            if blend == layer::Blend::Add {
                result = layer::clamp(attribute, result);
            }
            self.attributes[part].set(attribute, result);
        }
    }
}

/// The value of a parameter, if it is a number.
fn number(parameters: &[Option<AttributeValue>], number: usize) -> Option<f32> {
    match parameters.get(number).copied().flatten() {
        Some(AttributeValue::Scalar(value)) => Some(value),
        _ => None,
    }
}

/// Ends an action once it has been held for long enough. It starts when the value changes to it, so
/// one that is left as it is does not start again, even if the code is loaded again.
fn trigger(
    actions: &mut HashMap<String, (String, Duration)>,
    fixture: &Fixture,
    values: &mut AttributeValues,
    tick: Tick,
) {
    let mapper = &fixture.parts[0].mapper;
    if actions.is_empty() && values.get(Attribute::Control).is_none() {
        return;
    }
    let action = match values.get(Attribute::Control) {
        Some(AttributeValue::Action(Some(index))) => mapper.action(index),
        _ => None,
    };
    let Some(action) = action else {
        actions.remove(&fixture.id);
        return;
    };
    let started = match actions.get(&fixture.id) {
        Some((last, started)) if last == action => *started,
        _ => {
            actions.insert(fixture.id.clone(), (action.into(), tick.time));
            tick.time
        }
    };
    let elapsed = tick.time.saturating_sub(started).as_secs_f64();
    let hold = mapper.hold(action);
    if hold.is_some_and(|hold| elapsed >= hold) {
        values.set(Attribute::Control, AttributeValue::Action(None));
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use iridian_core::{
        UniverseId,
        layer::{Blend, LayerDeclaration},
        show::{Declarations, FixtureDeclaration, FixturePatch, Owner, Release, Target, Write},
    };
    use iridian_fixtures::{FixtureDefinition, Mapper, MapperOptions};

    use super::*;

    fn tick(number: u64) -> Tick {
        Tick {
            number,
            time: Duration::ZERO,
            next: Duration::ZERO,
        }
    }

    fn dimmer(values: &[(Target, Value)]) -> ShowGraph {
        layered(values, &[])
    }

    fn layered(values: &[(Target, Value)], layers: &[LayerDeclaration]) -> ShowGraph {
        let definition = FixtureDefinition::from_json(
            r#"{ "name": "Dimmer", "manufacturer": "Test", "shape": "dimmer", "modes": { "2ch": [
                { "name": "Dimmer", "attribute": "dimmer" }, { "name": "Macro", "default": 8 }
            ] } }"#,
        );
        let declarations = Declarations {
            fixtures: vec![FixtureDeclaration {
                id: "a".into(),
                definition: Arc::new(definition.unwrap()),
                patch: FixturePatch {
                    universe: 2.0,
                    address: 511.0,
                    mode: "2ch".into(),
                    ..Default::default()
                },
                declared_at: None,
            }],
            layers: layers.to_vec(),
            values: values
                .iter()
                .enumerate()
                .map(|(number, (target, value))| Write {
                    number,
                    target: target.clone(),
                    value: value.clone(),
                    written_at: None,
                })
                .collect(),
            ..Default::default()
        };
        ShowGraph::build(&declarations).unwrap()
    }

    fn level(value: f32) -> (Target, Value) {
        level_in("base", value)
    }

    fn level_in(layer: &str, value: f32) -> (Target, Value) {
        let target = Target::Attribute {
            owner: Owner::Layer { name: layer.into() },
            fixture: "a".into(),
            cell: None,
            attribute: Attribute::Dimmer,
        };
        (target, scalar(value))
    }

    fn scalar(value: f32) -> Value {
        Value::Attribute(AttributeValue::Scalar(value))
    }

    fn parameter(number: usize, value: f32) -> (Target, Value) {
        let what = String::new();
        let target = Target::Parameter {
            number,
            what,
            attribute: None,
        };
        (target, scalar(value))
    }

    /// Replaces a value, given the number of its target.
    fn overlay(show: &ShowGraph, number: usize, (target, value): (Target, Value)) -> OverlayValue {
        OverlayValue {
            number,
            place: show.resolve(&target).unwrap(),
            setting: value.into(),
        }
    }

    fn slots(frame: &Frame) -> Slots {
        *frame.universe(UniverseId::new(2).unwrap()).unwrap().slots
    }

    #[test]
    fn attributes_set_their_channels() {
        for (value, expected) in [
            (0.0, 0),
            (0.5, 128),
            (1.0, 255),
            (0.001, 0),
            (0.999, 255),
            (-1.0, 0),
            (9.0, 255),
        ] {
            let frame = Renderer::new().render(&dimmer(&[level(value)]), &[], tick(0));
            let slots = slots(&frame);
            assert_eq!(slots[510..], [expected, 8], "{value}");
            assert_eq!(slots[..510], [0; 510]);
        }
    }

    #[test]
    fn channels_have_their_default_if_nothing_sets_them() {
        let frame = Renderer::new().render(&dimmer(&[]), &[], tick(0));
        assert_eq!(slots(&frame)[510..], [0, 8]);
    }

    #[test]
    fn raw_values_win_over_attributes() {
        let raw = Target::FixtureChannel {
            fixture: "a".into(),
            channel: 1,
        };
        let show = dimmer(&[(raw, Value::Channel(7)), level(1.0)]);
        let frame = Renderer::new().render(&show, &[], tick(0));
        assert_eq!(slots(&frame)[510..], [7, 8]);
    }

    #[test]
    fn blackout_sends_zeros_on_every_universe() {
        let mut renderer = Renderer::new();
        let show = dimmer(&[level(1.0)]);
        renderer.set_blackout(true);
        assert_eq!(slots(&renderer.render(&show, &[], tick(0))), [0; 512]);
        renderer.set_blackout(false);
        let frame = renderer.render(&show, &[], tick(1));
        assert_eq!(slots(&frame)[510..], [255, 8]);
    }

    #[test]
    fn what_is_removed_from_the_show_goes_dark() {
        let mut renderer = Renderer::new();
        renderer.render(&dimmer(&[level(1.0)]), &[], tick(0));
        let frame = renderer.render(&ShowGraph::default(), &[], tick(1));
        assert_eq!(slots(&frame), [0; 512]);
    }

    #[test]
    fn the_overlay_replaces_the_base_layer() {
        let show = dimmer(&[level(1.0)]);
        let channel = Target::UniverseChannel {
            universe: 2,
            channel: 3,
        };
        let overlay = [
            overlay(&show, 0, level(0.5)),
            overlay(&show, 1, (channel, Value::Channel(9))),
        ];
        let mut renderer = Renderer::new();
        let first = slots(&renderer.render(&show, &overlay, tick(0)));
        assert_eq!((first[510], first[2]), (128, 9));
        // And only for as long as it is there.
        let second = slots(&renderer.render(&show, &[], tick(1)));
        assert_eq!((second[510], second[2]), (255, 0));
    }

    #[test]
    fn actions_are_held_once_for_as_long_as_they_take() {
        let definition = FixtureDefinition::from_json(
            r#"{ "name": "Lamp", "manufacturer": "Test", "shape": "other", "modes": { "2ch": [
                { "name": "Control", "attribute": "control", "default": 5, "ranges": [
                    { "range": [10, 10], "value": "reset", "hold": 3 },
                    { "range": [20, 20], "value": "quiet" }
                ] },
                { "name": "Other" }
            ] } }"#,
        );
        let mut show = dimmer(&[]);
        let fixture = &mut show.fixtures[0];
        fixture.channels = definition.as_ref().unwrap().modes["2ch"].clone();
        fixture.parts[0].mapper = Mapper::new(
            &definition.unwrap(),
            &fixture.channels,
            MapperOptions::default(),
            None,
        );
        let mut renderer = Renderer::new();
        let mut at = |seconds, action| {
            let place = Place::Attribute {
                owner: PlaceOwner::Layer(0),
                part: 0,
                attribute: Attribute::Control,
            };
            let value = Value::Attribute(AttributeValue::Action(action));
            let overlay = OverlayValue {
                number: 0,
                place,
                setting: value.into(),
            };
            let tick = Tick {
                number: 0,
                time: Duration::from_secs(seconds),
                next: Duration::ZERO,
            };
            slots(&renderer.render(&show, &[overlay], tick))[510]
        };
        assert_eq!(at(0, None), 5);
        assert_eq!(at(1, Some(0)), 10);
        assert_eq!(at(3, Some(0)), 10);
        assert_eq!(at(4, Some(0)), 5);
        assert_eq!(at(100, Some(0)), 5);
        // Again, once it has been something else.
        assert_eq!(at(101, None), 5);
        assert_eq!(at(102, Some(0)), 10);
        // Right away, and for as long as it is set.
        assert_eq!(at(103, Some(1)), 20);
        assert_eq!(at(900, Some(1)), 20);
        assert_eq!(at(901, Some(7)), 5);
    }

    fn declare_layer(
        name: &str,
        priority: f64,
        blend: Option<Blend>,
        level: usize,
    ) -> LayerDeclaration {
        LayerDeclaration {
            name: name.into(),
            priority,
            blend,
            attributes: None,
            level,
            declared_at: None,
        }
    }

    fn first_channel(show: &ShowGraph, overlay: &[OverlayValue], seconds: f64) -> u8 {
        let tick = Tick {
            number: 0,
            time: Duration::from_secs_f64(seconds),
            next: Duration::ZERO,
        };
        slots(&Renderer::new().render(show, overlay, tick))[510]
    }

    #[test]
    fn layers_are_merged_by_priority() {
        let layers = [
            declare_layer("low", 1.0, None, 1),
            declare_layer("master", 90.0, Some(Blend::Multiply), 2),
            declare_layer("high", 20.0, Some(Blend::Ltp), 3),
        ];
        let show = layered(
            &[
                level(0.2),
                level_in("low", 0.4),
                level_in("master", 0.5),
                level_in("high", 0.8),
            ],
            &layers,
        );
        assert_eq!(first_channel(&show, &[], 0.0), 102);
        // The level of `high` fades it to what is below, which is the highest of 0.2 and 0.4.
        let faded = [overlay(&show, 9, parameter(3, 0.5))];
        assert_eq!(first_channel(&show, &faded, 0.0), 77);
        let off = [overlay(&show, 9, parameter(3, 0.0))];
        assert_eq!(first_channel(&show, &off, 0.0), 51);
    }

    #[test]
    fn what_is_released_fades_out() {
        let layers = [declare_layer("top", 20.0, Some(Blend::Ltp), 1)];
        let show = layered(&[level(0.2), level_in("top", 1.0)], &layers);
        let mut released = overlay(&show, 1, level_in("top", 1.0));
        released.setting.released = Some(Release {
            at: 10.0,
            fade: 2.0,
        });
        for (time, expected) in [(9.0, 255), (10.0, 255), (11.0, 153), (12.0, 51), (99.0, 51)] {
            assert_eq!(first_channel(&show, &[released.clone()], time), expected);
        }
        // At once, and with nothing below.
        let mut released = overlay(&show, 0, level(0.2));
        released.setting.released = Some(Release { at: 0.0, fade: 0.0 });
        let show = dimmer(&[level(0.2)]);
        assert_eq!(first_channel(&show, &[released], 0.0), 0);
    }

    #[test]
    fn the_grand_master_dims_everything() {
        let show = dimmer(&[level(0.8)]);
        let master = [overlay(&show, 9, parameter(GRAND_MASTER, 0.5))];
        let mut renderer = Renderer::new();
        assert_eq!(
            slots(&renderer.render(&show, &master, tick(0)))[510..],
            [102, 8]
        );
        let mut sent = Sent::default();
        renderer.take_sent(&mut sent);
        let value = sent.attributes[0].get(Attribute::Dimmer);
        assert_eq!(value, Some(AttributeValue::Scalar(0.4)));
    }
}
