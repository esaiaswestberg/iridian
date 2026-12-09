//! Cue stacks that are running.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::Arc,
};

use iridian_core::{
    Place, ShowGraph,
    generator::Now,
    graph::{CueStack, PlaceOwner},
    playback::{PlaybackCommand, StackStatus},
    show::{CueTiming, Follow},
};
use iridian_fixtures::{Attribute, AttributeValue};

/// How many of the last cues are remembered.
const RECENT: usize = 16;

/// An attribute of a part of a fixture, by its position.
type Spot = (usize, Attribute);

/// A value, and how much of it there is, from 0 to 1.
type Level = (AttributeValue, f32);

pub struct StackState {
    pub name: Arc<str>,
    /// Whether it is new in this version of the code.
    pub fresh: bool,
    /// The position of the cue that it is at.
    current: Option<usize>,
    /// When it was last started. What was started later is on top.
    pub activated: u64,
    fades: HashMap<Spot, Fade>,
    /// When the last fade started and ends, in seconds.
    started: f64,
    done: f64,
    /// The beat on which the next cue follows, once that is known.
    follow_beat: Option<f64>,
    steps: u64,
    recent: VecDeque<Arc<str>>,
}

/// How a value changes.
struct Fade {
    from: From,
    /// The position of a write. Nothing if it is released.
    to: Option<usize>,
    /// In seconds.
    start: f64,
    length: f64,
    /// What it was in the last frame.
    last: Option<Level>,
    /// What it fades from was, likewise.
    last_from: Option<Level>,
}

#[derive(Clone, Copy)]
enum From {
    Nothing,
    Fixed(AttributeValue, f32),
    /// The position of a write, which may still change.
    Write(usize),
}

impl Fade {
    fn new(to: Option<usize>) -> Self {
        Self {
            from: From::Nothing,
            to,
            start: 0.0,
            length: 0.0,
            last: None,
            last_from: None,
        }
    }

    /// How much of it is over, from 0 to 1.
    fn progress(&self, time: f64) -> f32 {
        // The times of frames are not exact.
        let elapsed = time - self.start;
        if elapsed + 1e-9 >= self.length {
            1.0
        } else {
            (elapsed / self.length).max(0.0) as f32
        }
    }

    /// Starts to fade to something else.
    fn redirect(&mut self, to: Option<usize>, at: f64, start: f64, length: f64) {
        let progress = self.progress(at);
        if progress >= 1.0 {
            self.from = self.to.map_or(From::Nothing, From::Write);
        } else if progress > 0.0 {
            self.from = match self.last {
                Some((value, weight)) => From::Fixed(value, weight),
                None => From::Nothing,
            };
        }
        self.to = to;
        self.start = start;
        self.length = length;
    }

    /// Computes what it is at a time.
    fn advance(
        &mut self,
        time: f64,
        value: &mut impl FnMut(usize) -> Option<AttributeValue>,
    ) -> Option<Level> {
        let progress = self.progress(time);
        self.last = if progress >= 1.0 {
            // The rest may use a lot of time, and is not needed again.
            self.from = From::Nothing;
            self.to.and_then(&mut *value).map(|value| (value, 1.0))
        } else {
            let from = match self.from {
                From::Nothing => None,
                From::Fixed(value, weight) => Some((value, weight)),
                From::Write(i) => value(i).map(|value| (value, 1.0)),
            };
            self.last_from = from;
            let to = match progress > 0.0 {
                true => self.to.and_then(value),
                false => None,
            };
            match (from, to) {
                (None, None) => None,
                (None, Some(to)) => Some((to, progress)),
                (Some((from, weight)), None) => match progress > 0.0 {
                    true => Some((from, weight * (1.0 - progress))),
                    false => Some((from, weight)),
                },
                (Some((from, weight)), Some(to)) => {
                    let mixed = from.mix(&to, progress);
                    Some((mixed, weight + (1.0 - weight) * progress))
                }
            }
        };
        self.last
    }

    /// Whether nothing is left of it.
    fn is_over(&self, time: f64) -> bool {
        self.to.is_none() && self.progress(time) >= 1.0
    }
}

/// Where a stack is, if it has been played on time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Location {
    pub cue: Option<usize>,
    /// The one that it was at before that.
    pub before: Option<usize>,
    /// When it has gone from one to the other, in seconds.
    pub at: f64,
    /// How long that takes if it is released, in seconds.
    pub fade: f64,
}

/// The cue that GO goes to from another.
pub fn next_cue(stack: &CueStack, current: Option<usize>) -> Option<usize> {
    let Some(current) = current else {
        return (!stack.cues.is_empty()).then_some(0);
    };
    let is_last = current + 1 >= stack.cues.len();
    match stack.cues[current].timing.release {
        true if is_last => Some(0),
        _ if is_last => None,
        _ => Some(current + 1),
    }
}

/// How long it takes to get from one cue to another, in seconds.
pub fn length(stack: &CueStack, before: Option<usize>, cue: usize) -> f64 {
    let nothing = BTreeMap::new();
    let before = before.map_or(&nothing, |before| &stack.cues[before].state);
    let CueTiming {
        fade, fades, delay, ..
    } = &stack.cues[cue].timing;
    let state = &stack.cues[cue].state;
    let released = before.keys().filter(|spot| !state.contains_key(spot));
    let set = state
        .iter()
        .filter(|(spot, to)| before.get(spot) != Some(to));
    let changed = released.chain(set.map(|(spot, _)| spot));
    let lengths = changed.map(|(_, attribute)| fades.get(attribute).copied().unwrap_or(*fade));
    delay + lengths.reduce(f64::max).unwrap_or(*fade)
}

impl StackState {
    pub fn new(name: Arc<str>) -> Self {
        Self {
            name,
            fresh: true,
            current: None,
            activated: 0,
            fades: HashMap::new(),
            started: 0.0,
            done: 0.0,
            follow_beat: None,
            steps: 0,
            recent: VecDeque::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.current.is_some() || !self.fades.is_empty()
    }

    /// Carries on in another version of the show. `before` is the stack in the earlier one, by the
    /// names of cues, and `moved` finds where an attribute is now.
    pub fn adopt(
        &mut self,
        before: &[Arc<str>],
        stack: &CueStack,
        moved: impl Fn(Spot) -> Option<Spot>,
    ) {
        self.fresh = false;
        self.current = self.current.and_then(|i| {
            let name = before.get(i)?;
            let same = stack.cues.iter().position(|cue| cue.name == *name);
            same.or_else(|| Some(i.min(stack.cues.len().checked_sub(1)?)))
        });
        let state = self.current.map(|i| &stack.cues[i].state);
        let fades = std::mem::take(&mut self.fades).into_iter();
        let mut fades: HashMap<_, _> = fades
            .filter_map(|(spot, fade)| Some((moved(spot)?, fade)))
            .collect();
        fades.retain(|spot, fade| {
            let to = state.and_then(|state| state.get(spot)).copied();
            match (fade.to, to) {
                (None, None) => {}
                (Some(_), Some(_)) => fade.to = to,
                // Whether it is set is new, so it was not a part of the fade.
                _ => *fade = Fade::new(to),
            }
            // The writes that it fades from may no longer be there.
            fade.from = match fade.from {
                From::Write(_) => match fade.last_from {
                    Some((value, weight)) => From::Fixed(value, weight),
                    None => From::Nothing,
                },
                from => from,
            };
            fade.to.is_some() || fade.length > 0.0
        });
        for (spot, write) in state.into_iter().flatten() {
            fades
                .entry(*spot)
                .or_insert_with(|| Fade::new(Some(*write)));
        }
        self.fades = fades;
    }

    /// The cue that GO goes to.
    fn next(&self, stack: &CueStack) -> Option<usize> {
        next_cue(stack, self.current)
    }

    /// Goes to where it would be if it had been played on time. Everything else is as if it had never
    /// been anywhere.
    pub fn locate(&mut self, stack: &CueStack, to: &Location, activation: u64) {
        let before = std::mem::replace(self, Self::new(self.name.clone()));
        let was_active = before.is_active();
        if let Some(cue) = to.before {
            self.go_to(stack, cue, f64::NEG_INFINITY, activation);
        }
        match to.cue {
            Some(cue) => drop(self.go_to(stack, cue, to.at, activation)),
            None if to.before.is_some() => self.release(to.at, to.fade),
            None => {}
        }
        self.fresh = before.fresh;
        if was_active {
            self.activated = before.activated;
        }
        // The code only has to know of where it is now.
        self.steps = before.steps;
        self.recent = before.recent;
        if to.cue != before.current
            && let Some(cue) = to.cue
        {
            self.remember(stack, cue);
        }
    }

    /// Is at a cue that it has been at for a while, or at none. What the cue does when it is gone to has
    /// already happened.
    pub fn restore(&mut self, stack: &CueStack, cue: Option<usize>, time: f64, activation: u64) {
        let location = Location {
            cue,
            before: cue,
            at: time,
            fade: 0.0,
        };
        self.locate(stack, &location, activation);
        self.activated = activation;
    }

    /// Makes it known that it has gone to a cue.
    fn remember(&mut self, stack: &CueStack, cue: usize) {
        self.steps += 1;
        self.recent.push_back(stack.cues[cue].name.clone());
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }
    }

    pub fn go(&mut self, stack: &CueStack, time: f64, activation: u64) -> Vec<PlaybackCommand> {
        match self.next(stack) {
            Some(cue) => self.go_to(stack, cue, time, activation),
            None => Vec::new(),
        }
    }

    pub fn back(&mut self, stack: &CueStack, time: f64, activation: u64) -> Vec<PlaybackCommand> {
        match self.current.and_then(|current| current.checked_sub(1)) {
            Some(cue) => self.go_to(stack, cue, time, activation),
            None => Vec::new(),
        }
    }

    /// Goes to a cue. Returns what else is to be done then.
    pub fn go_to(
        &mut self,
        stack: &CueStack,
        position: usize,
        time: f64,
        activation: u64,
    ) -> Vec<PlaybackCommand> {
        let Some(cue) = stack.cues.get(position) else {
            return Vec::new();
        };
        if !self.is_active() {
            self.activated = activation;
        }
        self.current = Some(position);
        self.remember(stack, position);
        self.fade_to(Some(&cue.state), time, &cue.timing);
        cue.actions.clone()
    }

    pub fn release(&mut self, time: f64, fade: f64) {
        self.current = None;
        let timing = CueTiming {
            fade,
            ..CueTiming::default()
        };
        self.fade_to(None, time, &timing);
    }

    /// Fades to what is set in a cue. What it has in common with the last one is not affected.
    fn fade_to(&mut self, state: Option<&BTreeMap<Spot, usize>>, time: f64, timing: &CueTiming) {
        let start = time + timing.delay;
        let length = |attribute| timing.fades.get(&attribute).copied().unwrap_or(timing.fade);
        // Until all that changes is done.
        let mut longest: Option<f64> = None;
        let mut redirect = |fade: &mut Fade, to, attribute| {
            let length = length(attribute);
            fade.redirect(to, time, start, length);
            longest = Some(longest.unwrap_or(0.0).max(length));
        };
        for (spot, fade) in &mut self.fades {
            let to = state.and_then(|state| state.get(spot)).copied();
            if fade.to != to {
                redirect(fade, to, spot.1);
            }
        }
        for (spot, write) in state.into_iter().flatten() {
            self.fades.entry(*spot).or_insert_with(|| {
                let mut fade = Fade::new(None);
                redirect(&mut fade, Some(*write), spot.1);
                fade
            });
        }
        self.started = time;
        self.done = start + longest.unwrap_or(timing.fade);
        self.follow_beat = None;
    }

    /// Goes to the next cue by itself, if it is time for that. Returns what else is to be done then.
    ///
    /// `pace` is how many beats there are per second.
    pub fn follow(
        &mut self,
        stack: &CueStack,
        now: Now,
        pace: f64,
        activation: u64,
    ) -> Vec<PlaybackCommand> {
        let mut actions = Vec::new();
        // Frames can be late, and cues that take no time must not go on without end.
        for _ in 0..=stack.cues.len() {
            let Some(current) = self.current else { break };
            let due = match stack.cues[current].timing.follow {
                None => break,
                Some(Follow::After(seconds)) => self.done + seconds,
                Some(Follow::Beat) => {
                    if now.time < self.done {
                        break;
                    }
                    // It may have gone somewhere else meanwhile.
                    self.follow_beat
                        .take_if(|beat| *beat > now.beat + 1.0 + 1e-3);
                    let beat = *self.follow_beat.get_or_insert_with(|| {
                        let beat = now.beat - (now.time - self.done) * pace;
                        // If it was done on a beat, the next one is meant.
                        (beat + 1e-3).floor() + 1.0
                    });
                    now.time + (beat - now.beat) / pace
                }
            };
            // The times of frames and beats are not exact.
            if due > now.time + 1e-6 || self.next(stack).is_none() {
                break;
            }
            // As if it had been exactly on time, but not before what came last.
            let time = due.max(self.started);
            let next = self.next(stack).unwrap_or(0);
            actions.extend(self.go_to(stack, next, time, activation));
        }
        actions
    }

    /// Moves on to the next frame. Calls `merge` with every value that it has.
    pub fn advance(
        &mut self,
        time: f64,
        mut value: impl FnMut(usize) -> Option<AttributeValue>,
        merge: &mut Vec<(Spot, Level)>,
    ) {
        merge.clear();
        self.fades.retain(|spot, fade| {
            if let Some(level) = fade.advance(time, &mut value) {
                merge.push((*spot, level));
            }
            !fade.is_over(time)
        });
    }

    pub fn status(&self, show: &ShowGraph, stack: &CueStack, time: f64) -> StackStatus {
        let next = self.next(stack);
        let mut used = vec![false; stack.cues.len()];
        for fade in self.fades.values() {
            let from = match fade.from {
                From::Write(i) => Some(i),
                _ => None,
            };
            for write in from.into_iter().chain(fade.to) {
                if let Place::Attribute {
                    owner: PlaceOwner::Cue { cue, .. },
                    ..
                } = show.writes[write].place
                {
                    used[cue] = true;
                }
            }
        }
        // So that they are ready when it goes there.
        let before = self.current.and_then(|current| current.checked_sub(1));
        for cue in next.into_iter().chain(before) {
            used[cue] = true;
        }
        let name = |i: usize| stack.cues[i].name.clone();
        let length = self.done - self.started;
        let progress = (time - self.started) / length;
        StackStatus {
            name: self.name.clone(),
            current: self.current.map(name),
            next: next.map(name),
            progress: match length > 0.0 {
                true => progress.clamp(0.0, 1.0) as f32,
                false => 1.0,
            },
            used: (0..used.len()).filter(|i| used[*i]).map(name).collect(),
            steps: self.steps,
            recent: self.recent.clone(),
            activated: self.activated,
        }
    }
}
