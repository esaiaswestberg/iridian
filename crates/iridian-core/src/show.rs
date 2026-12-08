//! What a script says the show is.

use std::{collections::BTreeMap, fmt, sync::Arc};

use iridian_fixtures::{Attribute, AttributeValue, FixtureDefinition, MapperOptions};
use serde::Deserialize;

use crate::{
    Location, StageElement, Surfaces,
    generator::Generated,
    layer::{BASE, LayerDeclaration},
    playback::PlaybackCommand,
    timeline::EventDeclaration,
    transport::{MarkerDeclaration, TempoDeclaration, TrackDeclaration, TransportConfig},
};

/// Everything a script has declared. It has not been checked, so any of it may be nonsense.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declarations {
    pub fixtures: Vec<FixtureDeclaration>,
    pub groups: Vec<GroupDeclaration>,
    pub stage: Vec<StageElement>,
    pub surfaces: Surfaces,
    /// The MIDI devices that are used, each once.
    pub midi: Vec<MidiDeclaration>,
    /// Whether OSC messages are to be received.
    pub osc: bool,
    pub layers: Vec<LayerDeclaration>,
    pub effects: Vec<EffectDeclaration>,
    pub cue_stacks: Vec<CueStackDeclaration>,
    pub transport: TransportConfig,
    pub markers: Vec<MarkerDeclaration>,
    pub tempo_map: Vec<TempoDeclaration>,
    pub events: Vec<EventDeclaration>,
    pub tracks: Vec<TrackDeclaration>,
    /// The values that are written, at most one for each target.
    pub values: Vec<Write>,
    /// What to do once the show has been loaded.
    pub commands: Vec<Command>,
}

/// A call to `effect()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectDeclaration {
    pub name: String,
    pub layer: String,
    /// How long it takes to fade, in seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    /// The parameter for how much of it there is, from 0 to 1.
    pub size: usize,
    /// The parameter for how much faster it is than usual.
    pub speed: usize,
    /// The parameter for a tempo of its own. If that is 0, it has none.
    pub bpm: usize,
    /// Whether it carries on when the code is loaded again.
    pub keep: bool,
    /// Whether it is a part of the timeline, and not one that people know of.
    #[serde(default)]
    pub hidden: bool,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// A call to `cueStack()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CueStackDeclaration {
    pub name: String,
    pub layer: String,
    /// Whether cues keep what earlier ones have set.
    pub tracking: bool,
    #[serde(skip)]
    pub cues: Vec<CueDeclaration>,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// A call to `cue()`. What it sets is among [`Declarations::values`].
#[derive(Clone, Debug, PartialEq)]
pub struct CueDeclaration {
    pub timing: CueTiming,
    /// What it releases.
    pub releases: Vec<Target>,
    /// What happens on GO.
    pub actions: Vec<PlaybackCommand>,
}

/// What is said about a cue.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueTiming {
    /// Different from those of the others in its stack.
    pub name: String,
    /// How long it takes to fade, in seconds.
    pub fade: f64,
    /// How long some attributes take instead.
    pub fades: BTreeMap<Attribute, f64>,
    /// How long it waits before that, in seconds.
    pub delay: f64,
    /// When the next cue follows by itself.
    pub follow: Option<Follow>,
    /// Whether it releases everything that was set before it.
    pub release: bool,
}

/// When a cue follows another that is complete.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Follow {
    /// After some seconds.
    After(f64),
    /// On the next beat.
    Beat,
}

/// A call to `midi()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiDeclaration {
    /// The name of the device, or what it is called in the manifest.
    pub name: String,
    pub declared_at: Option<Location>,
}

/// A call to `fixture()`.
#[derive(Clone, Debug, PartialEq)]
pub struct FixtureDeclaration {
    pub id: String,
    pub definition: Arc<FixtureDefinition>,
    pub patch: FixturePatch,
    pub declared_at: Option<Location>,
}

/// A call to `group()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDeclaration {
    pub name: String,
    /// The ids of fixtures and cells, in order.
    pub members: Vec<String>,
    pub declared_at: Option<Location>,
}

/// Where a fixture is, which of its modes it is in, and what is known about it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixturePatch {
    /// For people.
    pub name: String,
    pub universe: f64,
    pub address: f64,
    pub mode: String,
    /// In metres.
    pub position: [f64; 3],
    /// In degrees, around its own Y axis, then X, then Z.
    pub rotation: [f64; 3],
    pub tags: Vec<String>,
    #[serde(default)]
    pub options: MapperOptions,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    /// The number of the target among all of the script's.
    pub number: usize,
    pub target: Target,
    pub value: Value,
    /// Where the target was first written to.
    pub written_at: Option<Location>,
}

/// Something that has a value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    /// An attribute of a fixture or one of its cells, in the attribute's own unit.
    Attribute {
        #[serde(default)]
        owner: Owner,
        fixture: String,
        #[serde(default)]
        cell: Option<usize>,
        attribute: Attribute,
    },
    /// A channel of a fixture, counted from 1. Values are 0 to 255.
    FixtureChannel { fixture: String, channel: u32 },
    /// A channel of a universe, both counted from 1. Values are 0 to 255.
    UniverseChannel { universe: u32, channel: u32 },
    /// A number that the engine uses, such as the level of a layer.
    Parameter {
        /// Counted from 0 by the SDK.
        number: usize,
        /// Describes it, such as "the level of layer 'fx'".
        what: String,
        /// What it is a value of, if it is not just a number.
        #[serde(default)]
        attribute: Option<Attribute>,
    },
}

/// The number of the parameter for the grand master. The SDK uses it, too.
pub const GRAND_MASTER: usize = 0;
/// The number of the one for the tempo, likewise.
pub const TEMPO: usize = 1;

/// What sets an attribute.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Owner {
    /// Code that writes to a layer.
    Layer {
        name: String,
    },
    Effect {
        name: String,
    },
    Cue {
        stack: String,
        /// Its name.
        cue: String,
    },
}

impl Default for Owner {
    fn default() -> Self {
        Self::Layer { name: BASE.into() }
    }
}

/// A fixture or one of its cells, for people.
pub fn part_name(fixture: &str, cell: Option<usize>) -> String {
    match cell {
        Some(cell) => format!("{fixture}.cells[{cell}]"),
        None => fixture.into(),
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Attribute {
                owner,
                fixture,
                cell,
                attribute,
            } => {
                write!(f, "the {attribute} of '{}'", part_name(fixture, *cell))?;
                match owner {
                    Owner::Layer { name } if name == BASE => Ok(()),
                    Owner::Layer { name } => write!(f, " in layer '{name}'"),
                    Owner::Effect { name } => write!(f, " in effect '{name}'"),
                    Owner::Cue { stack, cue } => write!(f, " in cue '{cue}' of '{stack}'"),
                }
            }
            Self::Parameter { what, .. } => f.write_str(what),
            Self::FixtureChannel { fixture, channel } => {
                write!(f, "channel {channel} of '{fixture}'")
            }
            Self::UniverseChannel { universe, channel } => {
                write!(f, "channel {channel} of universe {universe}")
            }
        }
    }
}

/// The value of a [`Target`].
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Attribute(AttributeValue),
    Channel(u8),
    /// An attribute that changes by itself.
    Generated(Generated),
}

/// A value, until it is released.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub value: Value,
    pub released: Option<Release>,
}

impl From<Value> for Setting {
    fn from(value: Value) -> Self {
        Self {
            value,
            released: None,
        }
    }
}

/// When something stopped setting a value, and how long it takes to fade out. Both are in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Release {
    pub at: f64,
    pub fade: f64,
}

impl Setting {
    /// How much of the value there is at a time, from 0 to 1.
    pub fn weight(&self, time: f64) -> f32 {
        match self.released {
            None => 1.0,
            Some(Release { at, .. }) if time < at => 1.0,
            Some(Release { at, fade }) if time < at + fade => (1.0 - (time - at) / fade) as f32,
            Some(_) => 0.0,
        }
    }
}

/// Something a script tells Iridian to do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    /// Sends zeros on all outputs, or stops doing so.
    Blackout { on: bool },
    /// Is for the engine. `seq` goes up with each of them.
    Playback { seq: u64, command: PlaybackCommand },
    /// Sends a message to a MIDI device, by its position in [`Declarations::midi`].
    Midi { device: usize, data: Vec<u8> },
    /// Sends an OSC message.
    Osc {
        to: String,
        address: String,
        args: Vec<OscArg>,
    },
}

/// What comes with an OSC message.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum OscArg {
    Int(i32),
    Float(f64),
    Text(String),
    Bool(bool),
}
