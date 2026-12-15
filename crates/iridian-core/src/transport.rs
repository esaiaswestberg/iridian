//! Where the show is in time.

use std::{collections::VecDeque, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{
    Location,
    tempo_map::TempoMap,
    timecode::{Timecode, TimecodeRate},
};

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

/// Where the tempo comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TempoSource {
    /// What code sets and people tap.
    #[default]
    Manual,
    /// The tempo map.
    Timeline,
    MidiClock,
    /// Ableton Link.
    Link,
    /// The music that is heard. It says where in the beat it is, but not which beat that is.
    Audio,
}

/// What a source says about the tempo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoSample {
    pub source: TempoSource,
    pub bpm: f64,
    /// How many beats there have been, if it knows.
    pub beat: Option<f64>,
}

/// A call to `transport.marker()`.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkerDeclaration {
    pub name: String,
    pub time: TimeInput,
    pub declared_at: Option<Location>,
}

/// A call to `track()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDeclaration {
    /// Its path, from the project.
    pub file: String,
    pub start: TimeInput,
    /// The name of the device to play it with.
    pub output: Option<String>,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// An audio file on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Its path, from the project.
    pub file: String,
    /// In seconds.
    pub start: f64,
    pub declared_at: Option<Location>,
}

/// All that is played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracks {
    pub tracks: Vec<Track>,
    /// The name of the device. Nothing if it does not matter.
    pub output: Option<String>,
}

/// A part of a call to `transport.tempoMap()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TempoDeclaration {
    pub at: TimeInput,
    pub bpm: f64,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// What code says about the transport.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransportConfig {
    pub source: ClockSource,
    pub frame_rate: TimecodeRate,
    /// How long it carries on by itself when timecode drops out, in seconds.
    pub freewheel: f64,
    pub tempo_source: TempoSource,
    pub beats_per_bar: u32,
    /// The name of the device that MIDI clock is from. Any, if left out.
    pub midi_clock_device: Option<String>,
    /// How many beats there are in what all apps that use Ableton Link start at the same time. A bar, if left
    /// out.
    pub link_quantum: Option<f64>,
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            source: ClockSource::default(),
            frame_rate: TimecodeRate::default(),
            freewheel: 1.0,
            tempo_source: TempoSource::default(),
            beats_per_bar: 4,
            midi_clock_device: None,
            link_quantum: None,
        }
    }
}

/// A point in time, as code writes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TimeInput {
    Seconds(f64),
    Timecode(String),
    /// A beat of a bar, if there is a tempo map. Both count from 1.
    Bar {
        bar: f64,
        beat: Option<f64>,
    },
    /// The name of a marker.
    Marker {
        marker: String,
    },
}

/// A point in time that has a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub name: String,
    /// In seconds.
    pub time: f64,
    pub declared_at: Option<Location>,
}

/// What points in time refer to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeMap {
    pub rate: TimecodeRate,
    /// In the order of the code.
    pub markers: Vec<Marker>,
    pub tempo: TempoMap,
}

impl TimeInput {
    /// In seconds.
    pub fn resolve(&self, map: &TimeMap) -> Result<f64, String> {
        match self {
            Self::Seconds(seconds) if seconds.is_finite() => Ok(seconds.max(0.0)),
            Self::Seconds(seconds) => Err(format!("{seconds} is not a time")),
            Self::Timecode(text) => Ok(Timecode::parse(text, map.rate)?.position()),
            Self::Bar { bar, beat } => {
                let time = map.tempo.bar(*bar, beat.unwrap_or(1.0));
                let time =
                    time.ok_or("Bars need a tempo map. Make one with transport.tempoMap()")?;
                Ok(time.max(0.0))
            }
            Self::Marker { marker } => {
                let mut markers = map.markers.iter();
                let found = markers.find(|other| other.name == *marker);
                let found = found.ok_or_else(|| format!("There is no marker '{marker}'"))?;
                Ok(found.time)
            }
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

/// What the audio that Iridian plays says about where the transport is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSample {
    /// That of the transport that it plays along with.
    pub epoch: u64,
    /// In seconds.
    pub position: f64,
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
    /// Changes when it starts, stops or goes somewhere else, unless timecode says so.
    pub epoch: u64,
    /// Whether it stays where it is until audio is heard.
    pub waiting: bool,
    /// How many events of the timeline there have been that the code has something to do for.
    pub fired: u64,
    /// The names of the last of them, up to now.
    pub recent: VecDeque<Arc<str>>,
    /// The section that it plays over and over, from and to, in seconds.
    pub looped: Option<(f64, f64)>,
}

impl TransportStatus {
    pub fn timecode(&self) -> Timecode {
        Timecode::at(self.position, self.frame_rate)
    }
}
