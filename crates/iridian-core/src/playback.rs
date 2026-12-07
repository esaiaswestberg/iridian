//! What the engine plays by itself, so that it carries on whatever the script does.

use std::{sync::Arc, time::Duration};

use serde::Deserialize;

/// The tempo until something sets it, in beats per minute.
pub const DEFAULT_BPM: f64 = 120.0;

/// Something a script or a person tells the engine to do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlaybackCommand {
    /// Sets the tempo.
    Bpm {
        bpm: f64,
    },
    /// Someone has tapped the tempo, at a time in seconds.
    Tap {
        at: f64,
    },
    StartEffect {
        name: String,
        /// Whether this is only for when the effect is new, as the code says it while it loads.
        #[serde(default)]
        initial: bool,
    },
    StopEffect {
        name: String,
        /// How long it takes to fade out, in seconds, if not as long as usual.
        #[serde(default)]
        fade: Option<f64>,
    },
    ToggleEffect {
        name: String,
    },
}

/// A point in time, and how the engine is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub time: Duration,
    /// How many beats there have been.
    pub beat: f64,
    /// In beats per minute.
    pub bpm: f64,
    /// The last tempo that code has set in a parameter. Others may have been set since.
    pub declared_bpm: Option<f32>,
    /// The last command that the engine has followed.
    pub applied: Applied,
    pub playback: Arc<PlaybackStatus>,
}

/// How what is being played is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackStatus {
    /// In the order of the show.
    pub effects: Vec<EffectStatus>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectStatus {
    pub name: Arc<str>,
    /// Whether it has been started, and not stopped.
    pub running: bool,
    /// How far it has faded in, from 0 to 1.
    pub level: f32,
    /// Where it is, at its own speed.
    pub time: f64,
    pub beat: f64,
}

/// Which command of which version of the code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub generation: u64,
    pub seq: u64,
}

impl Default for Moment {
    fn default() -> Self {
        Self {
            time: Duration::ZERO,
            beat: 0.0,
            bpm: DEFAULT_BPM,
            declared_bpm: None,
            applied: Applied::default(),
            playback: Arc::default(),
        }
    }
}
