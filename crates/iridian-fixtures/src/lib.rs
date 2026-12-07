//! Fixture model, definition schema, attributes, colour, attribute-to-channel mapping.

mod definition;
mod path;
mod validate;

pub use definition::{
    BeamAngle, CellLayout, ChannelRange, ChannelSpec, Emitter, FixtureDefinition, HexColor,
    Physical, RangeValue, Shape, WheelSlot,
};
pub use path::{AttributePath, ColorChannel, EmitterKind};
pub use validate::DefinitionError;
