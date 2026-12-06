//! Show graph types, attributes, colour, generators, merge.

mod frame;
pub mod graph;
mod location;
pub mod show;

pub use frame::{Frame, InvalidUniverse, Slots, UNIVERSE_SIZE, UniverseFrame, UniverseId};
pub use graph::{Fixture, GraphDiff, Problem, ShowGraph};
pub use location::Location;
