//! What the engine outputs.

use std::{fmt, num::NonZeroU32, sync::Arc, time::Duration};

pub const UNIVERSE_SIZE: usize = 512;

/// The channel values of one universe. Index 0 is channel 1.
pub type Slots = [u8; UNIVERSE_SIZE];

/// A universe number, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UniverseId(NonZeroU32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("universes are numbered from 1")]
pub struct InvalidUniverse;

impl UniverseId {
    pub fn new(number: u32) -> Result<Self, InvalidUniverse> {
        NonZeroU32::new(number).map(Self).ok_or(InvalidUniverse)
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }
}

impl fmt::Display for UniverseId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// One universe in a [`Frame`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniverseFrame {
    pub id: UniverseId,
    /// Shared with earlier frames for as long as nothing changes.
    pub slots: Arc<Slots>,
    /// The number of the frame in which the values last changed. Comparing this with the last frame
    /// seen tells whether the universe changed since, even if frames in between were missed.
    pub changed_in: u64,
}

/// An immutable snapshot of all universes in use, in ascending order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub number: u64,
    pub time: Duration,
    pub universes: Vec<UniverseFrame>,
}

impl Frame {
    pub fn universe(&self, id: UniverseId) -> Option<&UniverseFrame> {
        let index = self.universes.binary_search_by_key(&id, |u| u.id).ok()?;
        Some(&self.universes[index])
    }
}
