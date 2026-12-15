//! What is being played: effects and cue stacks.

use std::{collections::HashMap, sync::Arc, time::Duration};

use iridian_core::{
    ShowGraph,
    generator::Now,
    graph::{CueStack, Effect, GraphId},
    playback::{
        EffectStatus, PlaybackCommand, PlaybackStatus, Programmed, ProgrammerEdit, SavedPlayback,
        Started,
    },
};
use iridian_fixtures::{Attribute, AttributeValue};

use crate::{
    chase::Found,
    cues::{Location, StackState},
};

/// Everything that is started and stopped. It outlasts the code.
#[derive(Default)]
pub struct Playback {
    /// Which show this is for.
    show: Option<GraphId>,
    /// In the order of the show.
    effects: Vec<EffectState>,
    /// Likewise.
    pub stacks: Vec<StackState>,
    /// The fixture and the cell of each part, and the cues of each stack.
    parts: Vec<(String, Option<usize>)>,
    /// What is set by hand.
    programmer: Arc<Programmed>,
    /// Where that is in the show.
    pub programmed: Vec<(usize, Attribute, AttributeValue)>,
    cues: Vec<Vec<Arc<str>>>,
    /// Goes up whenever something is started.
    activations: u64,
    /// The last frame.
    last: Option<Now>,
}

struct EffectState {
    name: Arc<str>,
    /// Whether it is new in this version of the code.
    fresh: bool,
    running: bool,
    /// When it was last started. What was started later is on top.
    activated: u64,
    /// How far it has faded in, from 0 to 1.
    level: f64,
    /// How long it takes to fade out, if not as long as usual.
    fade_out: Option<f64>,
    /// Whether it has only just been started.
    starting: bool,
    /// Where it is, at its own speed.
    time: f64,
    beat: f64,
    /// How fast both are, per second.
    speed: (f64, f64),
}

impl EffectState {
    fn new(name: Arc<str>) -> Self {
        Self {
            name,
            fresh: true,
            running: false,
            activated: 0,
            level: 0.0,
            fade_out: None,
            starting: false,
            time: 0.0,
            beat: 0.0,
            speed: (1.0, 1.0),
        }
    }

    fn is_active(&self) -> bool {
        self.running || self.level > 0.0
    }

    fn start(&mut self, activation: u64) {
        if !self.running {
            self.activated = activation;
            self.starting = !self.is_active();
            self.running = true;
        }
    }

    /// Is as if it had been started or stopped some seconds ago.
    fn locate(&mut self, effect: &Effect, running: bool, elapsed: f64, activation: u64) {
        if running == self.running {
            return;
        }
        let part = |fade: f64| match fade > 0.0 {
            true => (elapsed / fade).clamp(0.0, 1.0),
            false => 1.0,
        };
        if running {
            self.start(activation);
            self.level = self.level.max(part(effect.fade_in));
        } else {
            self.stop(None);
            self.level = self.level.min(1.0 - part(effect.fade_out));
        }
    }

    fn stop(&mut self, fade: Option<f64>) {
        self.running = false;
        self.fade_out = fade;
    }

    /// Moves on to the next frame. The last one was `since` ago.
    fn advance(
        &mut self,
        effect: &Effect,
        now: Now,
        since: Now,
        tempo: f64,
        parameter: &impl Fn(usize) -> Option<f32>,
    ) {
        let number =
            |parameter_number, otherwise| parameter(parameter_number).map_or(otherwise, f64::from);
        let speed = number(effect.speed, 1.0);
        let own_bpm = Some(number(effect.bpm, 0.0)).filter(|bpm| *bpm > 0.0);
        if std::mem::take(&mut self.starting) {
            // In time with everything else.
            self.time = now.time * speed;
            let beat = own_bpm.map_or(now.beat, |bpm| now.time * bpm / 60.0);
            self.beat = beat * speed;
        } else {
            self.time += since.time * speed;
            let beats = own_bpm.map_or(since.beat, |bpm| since.time * bpm / 60.0);
            self.beat += beats * speed;
        }
        self.speed = (speed, own_bpm.unwrap_or(tempo) / 60.0 * speed);
        let fade = match self.running {
            true => effect.fade_in,
            false => -self.fade_out.unwrap_or(effect.fade_out),
        };
        let step = match (fade, self.running) {
            (0.0, true) => 1.0,
            (0.0, false) => -1.0,
            (fade, _) => since.time / fade,
        };
        self.level = (self.level + step).clamp(0.0, 1.0);
    }
}

/// What a source is, by its position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceKind {
    Effect(usize),
    Stack(usize),
}

/// Something that sets values in a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub kind: SourceKind,
    /// How much of it there is, from 0 to 1.
    pub weight: f32,
    /// Where it is, at its own speed.
    pub now: Now,
    activated: u64,
}

impl Playback {
    /// Starts to play another version of the show, if it is one. What is in both carries on.
    pub fn adopt(&mut self, show: &ShowGraph) {
        if self.show == Some(show.id) {
            return;
        }
        self.show = Some(show.id);
        let mut before = std::mem::take(&mut self.effects);
        let effects = show.effects.iter().map(|effect| {
            let known = before.iter().position(|state| state.name == effect.name);
            match known.map(|i| before.swap_remove(i)) {
                Some(state) if effect.keep => EffectState {
                    fresh: false,
                    ..state
                },
                _ => EffectState::new(effect.name.clone()),
            }
        });
        self.effects = effects.collect();
        self.adopt_stacks(show);
        self.place_programmed(show);
    }

    fn adopt_stacks(&mut self, show: &ShowGraph) {
        let parts = show.fixtures.iter().flat_map(|fixture| {
            let parts = fixture.parts.iter();
            parts.map(|part| (fixture.id.clone(), part.cell))
        });
        let parts_before = std::mem::replace(&mut self.parts, parts.collect());
        let positions: HashMap<_, _> = self.parts.iter().zip(0..).collect();
        let moved = |(part, attribute): (usize, Attribute)| {
            let part = *positions.get(parts_before.get(part)?)?;
            let initial = &show.part(part).initial;
            initial.get(attribute).map(|_| (part, attribute))
        };
        let cues = show.cue_stacks.iter();
        let cues = cues.map(|stack| stack.cues.iter().map(|cue| cue.name.clone()).collect());
        let cues_before = std::mem::replace(&mut self.cues, cues.collect());
        let mut before: Vec<_> = std::mem::take(&mut self.stacks)
            .into_iter()
            .zip(cues_before)
            .collect();
        let stacks = show.cue_stacks.iter().map(|stack| {
            let known = before
                .iter()
                .position(|(state, _)| state.name == stack.name);
            match known.map(|i| before.swap_remove(i)) {
                Some((mut state, cues)) => {
                    state.adopt(&cues, stack, moved);
                    state
                }
                None => StackState::new(stack.name.clone()),
            }
        });
        self.stacks = stacks.collect();
    }

    /// Finds what is set by hand in the show.
    fn place_programmed(&mut self, show: &ShowGraph) {
        let placed = self.programmer.iter().filter_map(|(place, value)| {
            let mut fixtures = show.fixtures.iter();
            let fixture = fixtures.find(|fixture| fixture.id == place.fixture)?;
            let part = fixture
                .parts
                .iter()
                .position(|part| part.cell == place.cell)?;
            fixture.parts[part].initial.get(place.attribute)?;
            Some((fixture.first_part + part, place.attribute, *value))
        });
        self.programmed = placed.collect();
    }

    /// Follows a command, at a time in seconds. Returns what else is to be done.
    pub fn execute(
        &mut self,
        show: &ShowGraph,
        command: &PlaybackCommand,
        time: f64,
    ) -> Vec<PlaybackCommand> {
        let find = |effects: &'_ mut Vec<EffectState>, name: &str| {
            effects.iter().position(|state| *state.name == *name)
        };
        self.activations += 1;
        let activation = self.activations;
        match command {
            PlaybackCommand::StartEffect { name, initial } => {
                if let Some(i) = find(&mut self.effects, name) {
                    let state = &mut self.effects[i];
                    // Otherwise, it may have been stopped since the code was first loaded.
                    if state.fresh || !initial {
                        state.start(self.activations);
                    }
                }
            }
            PlaybackCommand::StopEffect { name, fade } => {
                if let Some(i) = find(&mut self.effects, name) {
                    self.effects[i].stop(*fade);
                }
            }
            PlaybackCommand::ToggleEffect { name } => {
                if let Some(i) = find(&mut self.effects, name) {
                    let state = &mut self.effects[i];
                    match state.running {
                        true => state.stop(None),
                        false => state.start(self.activations),
                    }
                }
            }
            PlaybackCommand::Program(edits) => {
                let programmer = Arc::make_mut(&mut self.programmer);
                for ProgrammerEdit { place, value } in edits {
                    match value {
                        Some(value) => programmer.insert(place.clone(), *value),
                        None => programmer.remove(place),
                    };
                }
                self.place_programmed(show);
            }
            PlaybackCommand::ClearProgrammer => {
                self.programmer = Arc::default();
                self.programmed.clear();
            }
            PlaybackCommand::ReleaseAll { fade } => {
                for effect in &mut self.effects {
                    effect.stop(Some(*fade));
                }
                for stack in &mut self.stacks {
                    stack.release(time, *fade);
                }
                self.programmer = Arc::default();
                self.programmed.clear();
            }
            PlaybackCommand::Go { stack, initial } => {
                if let Some((state, stack)) = self.stack(show, stack)
                    && (state.fresh || !initial)
                {
                    return state.go(stack, time, activation);
                }
            }
            PlaybackCommand::Back { stack } => {
                if let Some((state, stack)) = self.stack(show, stack) {
                    return state.back(stack, time, activation);
                }
            }
            PlaybackCommand::GoTo {
                stack,
                cue,
                initial,
            } => {
                if let Some((state, stack)) = self.stack(show, stack)
                    && (state.fresh || !initial)
                    && let Some(cue) = stack.cues.iter().position(|other| *other.name == **cue)
                {
                    return state.go_to(stack, cue, time, activation);
                }
            }
            PlaybackCommand::ReleaseStack { stack, fade } => {
                if let Some((state, _)) = self.stack(show, stack) {
                    state.release(time, *fade);
                }
            }
            // These are for others.
            PlaybackCommand::Bpm { .. }
            | PlaybackCommand::Tap { .. }
            | PlaybackCommand::TempoSource { .. }
            | PlaybackCommand::TransportPlay { .. }
            | PlaybackCommand::TransportPause { .. }
            | PlaybackCommand::TransportSeek { .. }
            | PlaybackCommand::TransportLoop { .. }
            | PlaybackCommand::TransportClearLoop
            | PlaybackCommand::TransportSource { .. }
            | PlaybackCommand::TransportFreewheel { .. }
            | PlaybackCommand::Restore(_) => {}
        }
        Vec::new()
    }

    /// Is as it was, at a time in seconds. What is no longer in the show is left out.
    pub fn restore(&mut self, show: &ShowGraph, saved: &SavedPlayback, time: f64) {
        for (state, effect) in self.effects.iter_mut().zip(&show.effects) {
            if !effect.hidden {
                state.running = false;
                state.level = 0.0;
            }
        }
        for (state, stack) in self.stacks.iter_mut().zip(&show.cue_stacks) {
            state.restore(stack, None, time, 0);
        }
        for started in &saved.started {
            self.activations += 1;
            let activation = self.activations;
            match started {
                Started::Effect(name) => {
                    let mut effects = self.effects.iter_mut();
                    if let Some(state) = effects.find(|state| *state.name == **name) {
                        state.start(activation);
                        state.level = 1.0;
                    }
                }
                Started::Stack { name, cue } => {
                    if let Some((state, stack)) = self.stack(show, name)
                        && let Some(cue) = stack.cues.iter().position(|c| *c.name == **cue)
                    {
                        state.restore(stack, Some(cue), time, activation);
                    }
                }
            }
        }
        self.programmer = Arc::new(saved.programmer.iter().cloned().collect());
        self.place_programmed(show);
    }

    /// Goes to where the timeline is, at a time in seconds. Its own times start `origin` seconds later
    /// than the engine's.
    pub fn locate(&mut self, show: &ShowGraph, found: &Found, origin: f64, time: f64) {
        let effects = self.effects.iter_mut().zip(&show.effects);
        for ((state, effect), found) in effects.zip(&found.effects) {
            if let Some((running, since)) = found {
                self.activations += 1;
                let elapsed = time - origin - since;
                state.locate(effect, *running, elapsed, self.activations);
            }
        }
        let stacks = self.stacks.iter_mut().zip(&show.cue_stacks);
        let mut stacks: Vec<_> = stacks
            .zip(&found.stacks)
            .filter_map(|(stack, location)| Some((stack, location.as_ref()?)))
            .collect();
        // What is started later is on top.
        stacks.sort_by(|(_, a), (_, b)| a.at.total_cmp(&b.at));
        for ((state, stack), location) in stacks {
            self.activations += 1;
            let location = Location {
                at: location.at + origin,
                ..*location
            };
            state.locate(stack, &location, self.activations);
        }
    }

    /// Starts and stops the effects that are parts of the timeline.
    pub fn run_hidden(&mut self, show: &ShowGraph, running: &[bool]) {
        let effects = self.effects.iter_mut().zip(&show.effects);
        for ((state, effect), running) in effects.zip(running) {
            if effect.hidden && state.running != *running {
                self.activations += 1;
                match running {
                    true => state.start(self.activations),
                    false => state.stop(None),
                }
            }
        }
    }

    fn stack<'a>(
        &mut self,
        show: &'a ShowGraph,
        name: &str,
    ) -> Option<(&mut StackState, &'a CueStack)> {
        let i = self.stacks.iter().position(|state| *state.name == *name)?;
        Some((&mut self.stacks[i], &show.cue_stacks[i]))
    }

    /// Has cues follow others, if it is time for that. Returns what else is to be done then.
    pub fn follow(&mut self, show: &ShowGraph, now: Now, tempo: f64) -> Vec<PlaybackCommand> {
        let mut actions = Vec::new();
        for (state, stack) in self.stacks.iter_mut().zip(&show.cue_stacks) {
            self.activations += 1;
            actions.extend(state.follow(stack, now, tempo / 60.0, self.activations));
        }
        actions
    }

    /// Moves on to the next frame.
    pub fn advance(
        &mut self,
        show: &ShowGraph,
        now: Now,
        tempo: f64,
        parameter: impl Fn(usize) -> Option<f32>,
    ) {
        let last = self.last.replace(now).unwrap_or(now);
        let since = Now {
            frame: 0,
            time: now.time - last.time,
            beat: now.beat - last.beat,
        };
        for (state, effect) in self.effects.iter_mut().zip(&show.effects) {
            state.advance(effect, now, since, tempo, &parameter);
        }
    }

    /// Finds what sets values in a layer, from the lowest to the highest.
    pub fn sources(
        &self,
        show: &ShowGraph,
        layer: usize,
        now: Now,
        parameter: impl Fn(usize) -> Option<f32>,
        sources: &mut Vec<Source>,
    ) {
        sources.clear();
        for (i, (state, effect)) in self.effects.iter().zip(&show.effects).enumerate() {
            if effect.layer != layer || !state.is_active() {
                continue;
            }
            sources.push(Source {
                kind: SourceKind::Effect(i),
                weight: state.level as f32 * parameter(effect.size).unwrap_or(1.0),
                now: Now {
                    frame: now.frame,
                    time: state.time,
                    beat: state.beat,
                },
                activated: state.activated,
            });
        }
        for (i, (state, stack)) in self.stacks.iter().zip(&show.cue_stacks).enumerate() {
            if stack.layer == layer && state.is_active() {
                sources.push(Source {
                    kind: SourceKind::Stack(i),
                    weight: 1.0,
                    now,
                    activated: state.activated,
                });
            }
        }
        sources.sort_unstable_by_key(|source| source.activated);
    }

    /// How it is going to be at a time.
    pub fn status(&self, show: &ShowGraph, time: Duration) -> PlaybackStatus {
        let last = self.last.map_or(0.0, |last| last.time);
        let ahead = (time.as_secs_f64() - last).max(0.0);
        let effects = self.effects.iter().zip(&show.effects);
        let effects = effects.map(|(state, effect)| EffectStatus {
            name: state.name.clone(),
            running: state.running,
            level: state.level as f32,
            hidden: effect.hidden,
            time: state.time + state.speed.0 * ahead,
            beat: state.beat + state.speed.1 * ahead,
            activated: state.activated,
        });
        let stacks = self.stacks.iter().zip(&show.cue_stacks);
        let stacks = stacks.map(|(state, stack)| state.status(show, stack, time.as_secs_f64()));
        PlaybackStatus {
            effects: effects.collect(),
            stacks: stacks.collect(),
            programmer: self.programmer.clone(),
        }
    }
}
