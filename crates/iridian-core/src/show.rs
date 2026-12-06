//! What a script says the show is.

use serde::{Deserialize, Serialize};

use crate::Location;

/// Everything a script has declared. It has not been checked, so any of it may be nonsense.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declarations {
    pub fixtures: Vec<FixtureDeclaration>,
    /// The values written to the base layer, at most one for each target.
    pub values: Vec<Write>,
    /// What to do once the show has been loaded.
    pub commands: Vec<Command>,
}

/// A call to `fixture()`.
#[derive(Clone, Debug, PartialEq)]
pub struct FixtureDeclaration {
    pub id: String,
    pub patch: FixturePatch,
    pub declared_at: Option<Location>,
}

/// Where a fixture is, and the channels it has there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixturePatch {
    pub universe: f64,
    pub address: f64,
    pub channels: Vec<ChannelSpec>,
}

/// One channel of a fixture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSpec {
    pub name: String,
    /// The attribute that sets this channel, such as `dimmer`.
    #[serde(default)]
    pub attribute: Option<String>,
    /// The value when nothing sets it.
    #[serde(default)]
    pub default: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub target: Target,
    pub value: f64,
    /// Where the target was first written to.
    pub written_at: Option<Location>,
}

/// Something that has a value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    /// An attribute of a fixture, in the attribute's own unit.
    Attribute { fixture: String, attribute: String },
    /// A channel of a fixture, counted from 1. Values are 0 to 255.
    FixtureChannel { fixture: String, channel: u32 },
    /// A channel of a universe, both counted from 1. Values are 0 to 255.
    UniverseChannel { universe: u32, channel: u32 },
}

/// Something a script tells Iridian to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    /// Sends zeros on all outputs, or stops doing so.
    Blackout { on: bool },
}
