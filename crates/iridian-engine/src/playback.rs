//! Effects that are running.

use std::{sync::Arc, time::Duration};

use iridian_core::{
    ShowGraph,
    generator::Now,
    graph::{Effect, GraphId},
    playback::{EffectStatus, PlaybackCommand, PlaybackStatus},
};

/// Everything that is started and stopped. It outlasts the code.
#[derive(Default)]
pub struct Playback {
    /// Which show this is for.
    show: Option<GraphId>,
    /// In the order of the show.
    effects: Vec<EffectState>,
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

/// Something that sets values in a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    /// The position of the effect.
    pub effect: usize,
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
    }

    pub fn execute(&mut self, command: &PlaybackCommand) {
        let find = |effects: &'_ mut Vec<EffectState>, name: &str| {
            effects.iter().position(|state| *state.name == *name)
        };
        self.activations += 1;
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
            PlaybackCommand::Bpm { .. } | PlaybackCommand::Tap { .. } => {}
        }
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
        frame: u64,
        parameter: impl Fn(usize) -> Option<f32>,
        sources: &mut Vec<Source>,
    ) {
        sources.clear();
        for (i, (state, effect)) in self.effects.iter().zip(&show.effects).enumerate() {
            if effect.layer != layer || !state.is_active() {
                continue;
            }
            sources.push(Source {
                effect: i,
                weight: state.level as f32 * parameter(effect.size).unwrap_or(1.0),
                now: Now {
                    frame,
                    time: state.time,
                    beat: state.beat,
                },
                activated: state.activated,
            });
        }
        sources.sort_unstable_by_key(|source| source.activated);
    }

    /// How it is going to be at a time.
    pub fn status(&self, time: Duration) -> PlaybackStatus {
        let last = self.last.map_or(0.0, |last| last.time);
        let ahead = (time.as_secs_f64() - last).max(0.0);
        let effects = self.effects.iter().map(|state| EffectStatus {
            name: state.name.clone(),
            running: state.running,
            level: state.level as f32,
            time: state.time + state.speed.0 * ahead,
            beat: state.beat + state.speed.1 * ahead,
        });
        PlaybackStatus {
            effects: effects.collect(),
        }
    }
}
