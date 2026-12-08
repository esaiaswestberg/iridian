//! What the engine plays by itself, so that it carries on whatever the script does.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use iridian_fixtures::{Attribute, AttributeValue};
use serde::Deserialize;

use crate::transport::{ClockSource, TempoSource, TimeInput, TransportStatus};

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
    /// Goes to the next cue of a stack.
    Go {
        stack: String,
        /// As for effects.
        #[serde(default)]
        initial: bool,
    },
    /// Goes to the previous cue.
    Back {
        stack: String,
    },
    GoTo {
        stack: String,
        cue: String,
        #[serde(default)]
        initial: bool,
    },
    /// Sets values by hand, or takes them back. Code cannot do this.
    #[serde(skip)]
    Program(Vec<ProgrammerEdit>),
    /// Takes back everything that was set by hand.
    #[serde(skip)]
    ClearProgrammer,
    /// Stops all effects, and takes back everything that cue stacks set or that was set by hand.
    ReleaseAll {
        /// How long it takes, in seconds.
        #[serde(default)]
        fade: f64,
    },
    /// Takes back everything that a stack sets.
    ReleaseStack {
        stack: String,
        /// How long it takes, in seconds.
        fade: f64,
    },
    /// Has the transport run, unless something else decides that.
    TransportPlay {
        /// Whether this is only for when the first code of a show is loaded.
        #[serde(default)]
        initial: bool,
    },
    TransportPause {
        #[serde(default)]
        initial: bool,
    },
    TransportSeek {
        to: TimeInput,
        #[serde(default)]
        initial: bool,
    },
    TempoSource {
        source: TempoSource,
    },
    TransportSource {
        source: ClockSource,
    },
    /// Sets how long the transport carries on without timecode, in seconds.
    TransportFreewheel {
        seconds: f64,
    },
}

/// Something to set by hand.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgrammerEdit {
    pub place: ProgrammerPlace,
    /// Nothing to take it back.
    pub value: Option<AttributeValue>,
}

/// An attribute that can be set by hand. It may not be in the show.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProgrammerPlace {
    /// The id.
    pub fixture: String,
    pub cell: Option<usize>,
    pub attribute: Attribute,
}

/// What is set by hand.
pub type Programmed = BTreeMap<ProgrammerPlace, AttributeValue>;

/// A point in time, and how the engine is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub time: Duration,
    /// How many beats there have been.
    pub beat: f64,
    /// In beats per minute.
    pub bpm: f64,
    pub tempo_source: TempoSource,
    /// How many other apps there are that use Ableton Link.
    pub link_peers: u64,
    /// The last tempo that code has set in a parameter. Others may have been set since.
    pub declared_bpm: Option<f32>,
    /// The last command that the engine has followed.
    pub applied: Applied,
    pub playback: Arc<PlaybackStatus>,
    pub transport: TransportStatus,
}

/// How what is being played is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackStatus {
    /// In the order of the show.
    pub effects: Vec<EffectStatus>,
    /// In the order of the show.
    pub stacks: Vec<StackStatus>,
    pub programmer: Arc<Programmed>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackStatus {
    pub name: Arc<str>,
    /// The name of the cue it is at. Nothing if it has not started or is released.
    pub current: Option<Arc<str>>,
    /// The name of the cue that GO goes to, if any.
    pub next: Option<Arc<str>>,
    /// How much of the last fade is over, from 0 to 1.
    pub progress: f32,
    /// The names of cues whose values are used, or may be soon.
    pub used: Vec<Arc<str>>,
    /// How many times it has gone to a cue.
    pub steps: u64,
    /// The names of the last cues it has gone to, up to now.
    pub recent: VecDeque<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectStatus {
    pub name: Arc<str>,
    /// Whether it has been started, and not stopped.
    pub running: bool,
    /// How far it has faded in, from 0 to 1.
    pub level: f32,
    /// Whether it is a part of the timeline, and not one that people know of.
    pub hidden: bool,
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
            tempo_source: TempoSource::default(),
            link_peers: 0,
            declared_bpm: None,
            applied: Applied::default(),
            playback: Arc::default(),
            transport: TransportStatus::default(),
        }
    }
}
