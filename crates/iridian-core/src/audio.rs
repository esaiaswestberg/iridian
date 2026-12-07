//! What is known of sound.

use serde::Serialize;

/// How many narrow bands the spectrum has. Wider ones are made of them.
pub const BANDS: usize = 120;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AudioFeatures {
    /// From 0 to 1, which is a sine that is as loud as can be.
    pub level: f32,
    /// How much power there is in each band, where 1 is that sine. They are equally wide to the ear, from
    /// 20 Hz to 20 kHz.
    pub bands: Vec<f32>,
    /// How many times something has started to sound.
    pub onsets: u64,
    /// In beats per minute. 0 until it is known.
    pub bpm: f64,
}

impl Default for AudioFeatures {
    fn default() -> Self {
        Self {
            level: 0.0,
            bands: vec![0.0; BANDS],
            onsets: 0,
            bpm: 0.0,
        }
    }
}
