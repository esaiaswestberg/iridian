//! Fixture model, definition schema, attributes, colour, attribute-to-channel mapping.

mod attribute;
mod color;
mod definition;
mod mapper;
mod path;
mod validate;
mod values;

pub use attribute::{Attribute, AttributeKind, AttributeValue, Slot, Strobe};
pub use color::{Color, EmitterLevels};
pub use definition::{
    BeamAngle, CellLayout, ChannelRange, ChannelSpec, Emitter, FixtureDefinition, HexColor,
    Physical, RangeValue, Shape, WheelSlot,
};
pub use mapper::{Look, Mapper, MapperOptions, WhiteStrategy};
pub use path::{AttributePath, ColorChannel, EmitterKind};
pub use validate::DefinitionError;
pub use values::{AttributeValues, attributes};
