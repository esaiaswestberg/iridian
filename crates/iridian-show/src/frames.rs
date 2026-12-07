//! Turns what a script computes for a frame into values for the engine.

use std::sync::Arc;

use iridian_core::{Place, ShowGraph, show::Target};
use iridian_engine::{Overlay, OverlayValue};
use iridian_script::FrameUpdate;

/// Where a script's values go in a show.
pub struct Places {
    show: Arc<ShowGraph>,
    /// By the position of the target. An error is only worth telling if there is a value for it.
    places: Vec<Result<Place, Option<String>>>,
}

impl Places {
    pub fn new(show: Arc<ShowGraph>, targets: &[Target]) -> Self {
        let mut places = Self {
            show,
            places: Vec::new(),
        };
        places.add(targets);
        places
    }

    fn add(&mut self, targets: &[Target]) {
        let show = &self.show;
        let new = targets.iter().map(|target| show.resolve(target));
        self.places.extend(new.map(|place| place.map_err(Some)));
    }

    /// Where a target's value goes, by its number.
    pub fn get(&self, target: usize) -> Option<Place> {
        self.places.get(target)?.as_ref().ok().copied()
    }

    /// The values that replace the show's own. Calls `problem` about those that go nowhere, once.
    pub fn overlay(&mut self, update: &FrameUpdate, mut problem: impl FnMut(String)) -> Overlay {
        self.add(&update.new_targets);
        let mut overlay = Vec::with_capacity(update.values.len());
        for (target, setting) in &update.values {
            match &mut self.places[*target] {
                Ok(place) => overlay.push(OverlayValue {
                    number: *target,
                    place: *place,
                    setting: setting.clone(),
                }),
                Err(error) => {
                    if let Some(error) = error.take() {
                        problem(error);
                    }
                }
            }
        }
        overlay
    }
}
