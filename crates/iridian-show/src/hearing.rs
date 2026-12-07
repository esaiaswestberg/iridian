//! What the sound is like that the show reacts to.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use arc_swap::ArcSwap;
use iridian_audio::{analysis::Analyser, input::Block};
use iridian_core::{
    audio::AudioFeatures,
    transport::{TempoSample, TempoSource},
};
use iridian_engine::EngineCommands;

/// What was heard longer ago than this is over.
const SILENCE: Duration = Duration::from_millis(250);

/// How long to listen if nobody wants to know any more.
const PATIENCE: Duration = Duration::from_secs(5);

/// Sound that comes later than this does not belong to what was before.
const LONGEST_GAP: Duration = Duration::from_millis(100);

/// Turns sound into what code can use.
pub struct Hearing {
    commands: EngineCommands,
    analyser: Mutex<Option<State>>,
    features: ArcSwap<AudioFeatures>,
    /// When something was last heard.
    heard: Mutex<Option<Instant>>,
    /// When code last wanted to know.
    asked: Mutex<Option<Instant>>,
}

struct State {
    rate: f64,
    analyser: Analyser,
    start: Instant,
    /// When the sound goes on.
    end: Instant,
    /// How many onsets there were before.
    onsets: u64,
}

impl Hearing {
    pub fn new(commands: EngineCommands) -> Self {
        Self {
            commands,
            analyser: Mutex::default(),
            features: ArcSwap::default(),
            heard: Mutex::default(),
            asked: Mutex::default(),
        }
    }

    /// Whether there is any need to listen.
    pub fn is_wanted(&self) -> bool {
        let asked = *self.asked.lock().unwrap();
        asked.is_some_and(|asked| asked.elapsed() < PATIENCE)
    }

    /// For code.
    pub fn features(&self) -> Arc<AudioFeatures> {
        *self.asked.lock().unwrap() = Some(Instant::now());
        let features = self.features.load_full();
        let heard = *self.heard.lock().unwrap();
        match heard {
            Some(heard) if heard.elapsed() < SILENCE => features,
            _ => Arc::new(AudioFeatures {
                onsets: features.onsets,
                bpm: features.bpm,
                ..AudioFeatures::default()
            }),
        }
    }

    /// Takes in sound.
    pub fn hear(&self, block: Block) {
        let mut state = self.analyser.lock().unwrap();
        let goes_on = |state: &State| {
            let gap = block.at.saturating_duration_since(state.end);
            let overlap = state.end.saturating_duration_since(block.at);
            state.rate == block.rate && gap.max(overlap) < LONGEST_GAP
        };
        if !state.as_ref().is_some_and(goes_on) {
            *state = Some(State {
                rate: block.rate,
                analyser: Analyser::new(block.rate),
                start: block.at,
                end: block.at,
                onsets: self.features.load().onsets,
            });
        }
        let Some(state) = &mut *state else { return };
        let time = block.at.saturating_duration_since(state.start);
        let length = block.samples.len() as f64 / block.rate;
        state.end = block.at + Duration::from_secs_f64(length);
        let pulse = state
            .analyser
            .push(time.as_secs_f64(), block.rate, block.samples);
        let found = state.analyser.features();
        let before = self.features.load().bpm;
        self.features.store(Arc::new(AudioFeatures {
            onsets: state.onsets + found.onsets,
            bpm: if found.bpm > 0.0 { found.bpm } else { before },
            ..found.clone()
        }));
        *self.heard.lock().unwrap() = Some(Instant::now());
        if let Some(pulse) = pulse {
            let at = state.start + Duration::from_secs_f64(pulse.time.max(0.0));
            let sample = TempoSample {
                source: TempoSource::Audio,
                bpm: pulse.bpm,
                beat: Some(pulse.phase),
            };
            self.commands.tempo(at, sample);
        }
    }
}
