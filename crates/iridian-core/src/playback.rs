//! What the engine plays by itself, so that it carries on whatever the script does.

use std::time::Duration;

use serde::Deserialize;

/// The tempo until something sets it, in beats per minute.
pub const DEFAULT_BPM: f64 = 120.0;

/// Something a script or a person tells the engine to do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlaybackCommand {
    /// Sets the tempo.
    Bpm { bpm: f64 },
    /// Someone has tapped the tempo, at a time in seconds.
    Tap { at: f64 },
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
        }
    }
}
