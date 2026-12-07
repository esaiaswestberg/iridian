//! Has things happen at their time.

use std::{collections::VecDeque, sync::Arc};

use iridian_core::{
    ShowGraph,
    playback::PlaybackCommand,
    timeline::{Point, TimelineEvent},
};

use crate::transport::Step;

/// How many of the last events are remembered.
const RECENT: usize = 64;

/// Outlasts the code. All times are those of the transport, in seconds.
#[derive(Default)]
pub struct TimelineState {
    /// What of that at the last position is still to happen.
    here: Here,
    /// Where the transport has last gone without playing what is in between.
    jumped_to: Option<f64>,
    /// Where it was when everything was released, unless it has gone somewhere else since.
    released_at: Option<f64>,
    /// How many events there have been that the code has something to do for.
    pub fired: u64,
    /// The names of the last of them.
    pub recent: VecDeque<Arc<str>>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Here {
    #[default]
    Everything,
    /// All that does not count when going there.
    Rest,
    Nothing,
}

/// Whether an event is left out when the transport has gone right to its start, as it happens as soon
/// as it goes on.
fn waits(event: &TimelineEvent) -> bool {
    !event.chase || event.actions.calls_code || event.actions.only_code
}

impl TimelineState {
    /// The transport has gone to a position.
    pub fn jump(&mut self, to: f64) {
        self.here = Here::Rest;
        self.jumped_to = Some(to);
        self.released_at = None;
    }

    /// What has happened before a position, and still matters there.
    pub fn before(show: &ShowGraph, position: f64) -> impl Iterator<Item = &Point> {
        show.timeline.until(position).iter().filter(move |point| {
            let event = &show.timeline.events[point.event];
            event.chase && (point.time < position || point.is_end || !waits(event))
        })
    }

    /// What happens in a frame, and when.
    pub fn play<'a>(
        &mut self,
        show: &'a ShowGraph,
        step: Step,
    ) -> Vec<(f64, &'a [PlaybackCommand])> {
        if !step.playing && step.to <= step.from {
            return Vec::new();
        }
        let here = std::mem::replace(&mut self.here, Here::Nothing);
        let including_start = here != Here::Nothing;
        let points = show.timeline.crossed(step.from, step.to, including_start);
        let mut happens = Vec::new();
        for point in points {
            let event = &show.timeline.events[point.event];
            if here == Here::Rest && point.time == step.from && (point.is_end || !waits(event)) {
                continue;
            }
            let actions = &event.actions;
            if point.is_end {
                happens.push((point.time, &*actions.end_commands));
                continue;
            }
            if !actions.only_code {
                happens.push((point.time, &*actions.commands));
            }
            if actions.only_code || actions.calls_code {
                self.fired += 1;
                self.recent.push_back(event.name.clone());
                if self.recent.len() > RECENT {
                    self.recent.pop_front();
                }
            }
        }
        happens
    }

    /// Everything is released.
    pub fn release(&mut self, position: f64) {
        self.released_at = Some(position);
    }

    /// Calls a function with the position of every effect that runs at a position.
    pub fn running(&self, show: &ShowGraph, position: f64, mut run: impl FnMut(usize)) {
        for event in show.timeline.active(position) {
            let event = &show.timeline.events[event];
            let was_in = |position: f64| {
                event.time < position && event.end.is_some_and(|end| position < end)
            };
            let released = self
                .released_at
                .is_some_and(|at| at == event.time || was_in(at));
            if !released && (event.chase || !self.jumped_to.is_some_and(was_in)) {
                event.effects.iter().copied().for_each(&mut run);
            }
        }
    }
}
