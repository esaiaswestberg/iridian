//! Where the show is in time.

use std::{collections::VecDeque, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::timecode::{Timecode, TimecodeRate};

/// Where the transport gets its time from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClockSource {
    /// Iridian itself.
    #[default]
    Internal,
    /// The audio that Iridian plays.
    Audio,
    /// MIDI timecode.
    Mtc,
    /// Linear timecode, which is sound.
    Ltc,
    ArtnetTc,
}

impl ClockSource {
    /// Whether something outside Iridian decides where the transport is.
    pub fn is_external(self) -> bool {
        match self {
            Self::Internal | Self::Audio => false,
            Self::Mtc | Self::Ltc | Self::ArtnetTc => true,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Audio => "audio",
            Self::Mtc => "mtc",
            Self::Ltc => "ltc",
            Self::ArtnetTc => "artnet-tc",
        }
    }
}

/// What code says about the transport.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportConfig {
    pub source: ClockSource,
    pub frame_rate: TimecodeRate,
    /// How long it carries on by itself when timecode drops out, in seconds.
    pub freewheel: f64,
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            source: ClockSource::default(),
            frame_rate: TimecodeRate::default(),
            freewheel: 1.0,
        }
    }
}

/// A point in time, as code writes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TimeInput {
    Seconds(f64),
    Timecode(String),
}

impl TimeInput {
    /// In seconds.
    pub fn resolve(&self, rate: TimecodeRate) -> Result<f64, String> {
        match self {
            Self::Seconds(seconds) if seconds.is_finite() => Ok(seconds.max(0.0)),
            Self::Seconds(seconds) => Err(format!("{seconds} is not a time")),
            Self::Timecode(text) => Ok(Timecode::parse(text, rate)?.position()),
        }
    }
}

/// What a clock source says about where the transport is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockSample {
    pub source: ClockSource,
    /// In seconds.
    pub position: f64,
    /// Whether it goes on from there. Otherwise, it stays there.
    pub running: bool,
    /// How long it is until the next one, in seconds.
    pub interval: f64,
    /// How long a frame is, in seconds.
    pub frame: f64,
}

/// How an external clock is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockSignal {
    /// There is none, or the source is not an external one.
    #[default]
    None,
    Present,
    /// There was until a moment ago. The transport carries on by itself.
    Freewheel,
}

/// How the transport is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransportStatus {
    pub source: ClockSource,
    pub frame_rate: TimecodeRate,
    /// In seconds.
    pub position: f64,
    pub playing: bool,
    pub signal: ClockSignal,
    /// How many events of the timeline there have been that the code has something to do for.
    pub fired: u64,
    /// The names of the last of them, up to now.
    pub recent: VecDeque<Arc<str>>,
}

impl TransportStatus {
    pub fn timecode(&self) -> Timecode {
        Timecode::at(self.position, self.frame_rate)
    }
}
