//! The channel values being worked on, and their publication as frames.

use std::{collections::BTreeMap, sync::Arc};

use iridian_core::{Frame, Slots, UNIVERSE_SIZE, UniverseFrame, UniverseId};

use crate::Tick;

struct Universe {
    working: Box<Slots>,
    published: Arc<Slots>,
    changed_in: u64,
}

/// Universes by number, allocated when first written to.
///
/// A universe that has been used is kept, as zeros, even if nothing writes to it any more. If it
/// disappeared, a fixture would hold its last look instead of going dark.
#[derive(Default)]
pub struct Universes(BTreeMap<UniverseId, Universe>);

impl Universes {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets every channel in use to zero, ready for the next frame to be written.
    pub fn clear(&mut self) {
        for universe in self.0.values_mut() {
            universe.working.fill(0);
        }
    }

    /// The values of a universe, to be written to. Allocates it if it is new.
    pub fn slots_mut(&mut self, id: UniverseId, tick: Tick) -> &mut Slots {
        let universe = self.0.entry(id).or_insert_with(|| Universe {
            working: Box::new([0; UNIVERSE_SIZE]),
            published: Arc::new([0; UNIVERSE_SIZE]),
            changed_in: tick.number,
        });
        &mut universe.working
    }

    /// Publishes what has been written as a frame. Universes that are unchanged share their values
    /// with the previous frame.
    pub fn publish(&mut self, tick: Tick) -> Frame {
        let universes = self.0.iter_mut().map(|(&id, universe)| {
            if *universe.working != *universe.published {
                universe.published = Arc::new(*universe.working);
                universe.changed_in = tick.number;
            }
            UniverseFrame {
                id,
                slots: universe.published.clone(),
                changed_in: universe.changed_in,
            }
        });
        Frame {
            number: tick.number,
            time: tick.time,
            universes: universes.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn id(number: u32) -> UniverseId {
        UniverseId::new(number).unwrap()
    }

    fn tick(number: u64) -> Tick {
        Tick {
            number,
            time: Duration::ZERO,
            next: Duration::ZERO,
        }
    }

    #[test]
    fn only_universes_that_are_written_to_exist() {
        let mut universes = Universes::new();
        assert!(universes.publish(tick(0)).universes.is_empty());
        universes.slots_mut(id(u32::MAX), tick(1))[511] = 9;
        universes.slots_mut(id(7), tick(1))[0] = 5;
        let frame = universes.publish(tick(1));
        let ids: Vec<_> = frame.universes.iter().map(|u| u.id.get()).collect();
        assert_eq!(ids, [7, u32::MAX]);
        assert_eq!(frame.universe(id(7)).unwrap().slots[0], 5);
        assert_eq!(frame.universe(id(u32::MAX)).unwrap().slots[511], 9);
        assert_eq!(frame.universe(id(8)), None);
        assert!(UniverseId::new(0).is_err());
    }

    #[test]
    fn only_changed_universes_are_copied() {
        let mut universes = Universes::new();
        universes.slots_mut(id(1), tick(0))[0] = 1;
        universes.slots_mut(id(2), tick(0))[0] = 1;
        let first = universes.publish(tick(0));
        universes.clear();
        universes.slots_mut(id(1), tick(1))[0] = 1;
        universes.slots_mut(id(2), tick(1))[0] = 2;
        let second = universes.publish(tick(1));
        assert!(Arc::ptr_eq(
            &first.universes[0].slots,
            &second.universes[0].slots
        ));
        let changed: Vec<_> = second.universes.iter().map(|u| u.changed_in).collect();
        assert_eq!(changed, [0, 1]);
        // Frames already published are not affected by later ones.
        assert_eq!(first.universes[1].slots[0], 1);
    }

    #[test]
    fn a_universe_no_longer_written_to_goes_to_zero() {
        let mut universes = Universes::new();
        universes.slots_mut(id(1), tick(0))[3] = 200;
        universes.publish(tick(0));
        universes.clear();
        let frame = universes.publish(tick(1));
        assert_eq!(*frame.universes[0].slots, [0; UNIVERSE_SIZE]);
        assert_eq!(frame.universes[0].changed_in, 1);
    }

    #[test]
    fn a_new_universe_counts_as_changed_even_if_all_zero() {
        let mut universes = Universes::new();
        universes.slots_mut(id(1), tick(6));
        assert_eq!(universes.publish(tick(6)).universes[0].changed_in, 6);
    }
}
