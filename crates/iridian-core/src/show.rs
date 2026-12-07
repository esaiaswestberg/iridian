//! What a script says the show is.

use std::{fmt, sync::Arc};

use iridian_fixtures::{Attribute, AttributeValue, FixtureDefinition, MapperOptions};
use serde::Deserialize;

use crate::{Location, Surfaces};

/// Everything a script has declared. It has not been checked, so any of it may be nonsense.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declarations {
    pub fixtures: Vec<FixtureDeclaration>,
    pub groups: Vec<GroupDeclaration>,
    pub surfaces: Surfaces,
    /// The MIDI devices that are used, each once.
    pub midi: Vec<MidiDeclaration>,
    /// Whether OSC messages are to be received.
    pub osc: bool,
    /// The values written to the base layer, at most one for each target.
    pub values: Vec<Write>,
    /// What to do once the show has been loaded.
    pub commands: Vec<Command>,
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
        fixture: String,
        #[serde(default)]
        cell: Option<usize>,
        attribute: Attribute,
    },
    /// A channel of a fixture, counted from 1. Values are 0 to 255.
    FixtureChannel { fixture: String, channel: u32 },
    /// A channel of a universe, both counted from 1. Values are 0 to 255.
    UniverseChannel { universe: u32, channel: u32 },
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
                fixture,
                cell,
                attribute,
            } => write!(f, "the {attribute} of '{}'", part_name(fixture, *cell)),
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Attribute(AttributeValue),
    Channel(u8),
}

/// Something a script tells Iridian to do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    /// Sends zeros on all outputs, or stops doing so.
    Blackout { on: bool },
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
