//! Finds out how things would be if the timeline had been played up to some point.

use std::collections::{HashMap, VecDeque};

use iridian_core::{ShowGraph, playback::PlaybackCommand, show::Follow, timeline::Point};

use crate::cues::{self, Location};

/// How many cues and commands there can be at most. Cues can make each other go without end.
const MOST_STEPS: usize = 20_000;

/// How things are. All times are those of the transport, in seconds.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Where each stack is. Nothing for those that the timeline has nothing to do with.
    pub stacks: Vec<Option<Location>>,
    /// Whether each effect is running, and since when. Likewise.
    pub effects: Vec<Option<(bool, f64)>>,
    pub bpm: Option<f64>,
}

/// The beats at the current tempo.
#[derive(Clone, Copy)]
pub struct Beats {
    /// The beat at some time.
    pub anchor: (f64, f64),
    pub per_second: f64,
}

/// Plays some points, up to a time.
pub fn find<'a>(
    show: &'a ShowGraph,
    points: impl Iterator<Item = &'a Point>,
    until: f64,
    beats: Beats,
) -> Found {
    let mut chase = Chase {
        show,
        beats,
        found: Found {
            stacks: vec![None; show.cue_stacks.len()],
            effects: vec![None; show.effects.len()],
            bpm: None,
        },
        lengths: HashMap::new(),
        steps: 0,
    };
    for event in show.timeline.events.iter().filter(|event| event.chase) {
        chase.touch(&event.actions.commands);
        chase.touch(&event.actions.end_commands);
    }
    chase.run(&show.initial, 0.0);
    for point in points {
        chase.advance(point.time);
        let actions = &show.timeline.events[point.event].actions;
        match point.is_end {
            true => chase.run(&actions.end_commands, point.time),
            false => chase.run(&actions.commands, point.time),
        }
    }
    chase.advance(until);
    chase.found
}

struct Chase<'a> {
    show: &'a ShowGraph,
    beats: Beats,
    found: Found,
    /// How long it takes to get from one cue of a stack to another.
    lengths: HashMap<(usize, Option<usize>, usize), f64>,
    steps: usize,
}

impl<'a> Chase<'a> {
    fn stack(&self, name: &str) -> Option<usize> {
        let mut stacks = self.show.cue_stacks.iter();
        stacks.position(|stack| *stack.name == *name)
    }

    fn effect(&self, name: &str) -> Option<usize> {
        let mut effects = self.show.effects.iter();
        effects.position(|effect| *effect.name == *name)
    }

    /// Notes what commands have to do with.
    fn touch(&mut self, commands: &[PlaybackCommand]) {
        for command in commands {
            match command {
                PlaybackCommand::StartEffect { name, .. }
                | PlaybackCommand::StopEffect { name, .. }
                | PlaybackCommand::ToggleEffect { name } => {
                    if let Some(i) = self.effect(name) {
                        self.found.effects[i] = Some((false, 0.0));
                    }
                }
                PlaybackCommand::Go { stack, .. }
                | PlaybackCommand::Back { stack }
                | PlaybackCommand::GoTo { stack, .. }
                | PlaybackCommand::ReleaseStack { stack, .. } => {
                    if let Some(i) = self.stack(stack)
                        && self.found.stacks[i].is_none()
                    {
                        self.found.stacks[i] = Some(Location::default());
                        let show = self.show;
                        for cue in &show.cue_stacks[i].cues {
                            self.touch(&cue.actions);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Follows commands, and those that follow from them.
    fn run(&mut self, commands: &[PlaybackCommand], time: f64) {
        let mut queue: VecDeque<_> = commands.iter().collect();
        while let Some(command) = queue.pop_front() {
            self.steps += 1;
            if self.steps > MOST_STEPS {
                return;
            }
            queue.extend(self.execute(command, time));
        }
    }

    fn execute(&mut self, command: &PlaybackCommand, time: f64) -> &'a [PlaybackCommand] {
        match command {
            PlaybackCommand::StartEffect { name, .. } => self.set_effect(name, |_| true, time),
            PlaybackCommand::StopEffect { name, .. } => self.set_effect(name, |_| false, time),
            PlaybackCommand::ToggleEffect { name } => self.set_effect(name, |is| !is, time),
            PlaybackCommand::Bpm { bpm } => self.found.bpm = Some(*bpm),
            PlaybackCommand::ReleaseAll { fade } => {
                for effect in self.found.effects.iter_mut().flatten() {
                    *effect = (false, time);
                }
                for stack in self.found.stacks.iter_mut().flatten() {
                    release(stack, time, *fade);
                }
            }
            PlaybackCommand::ReleaseStack { stack, fade } => {
                if let Some(i) = self.stack(stack)
                    && let Some(stack) = &mut self.found.stacks[i]
                {
                    release(stack, time, *fade);
                }
            }
            PlaybackCommand::Go { stack, .. } => {
                if let Some((i, location)) = self.located(stack)
                    && let Some(cue) = cues::next_cue(&self.show.cue_stacks[i], location.cue)
                {
                    return self.go_to(i, cue, time);
                }
            }
            PlaybackCommand::Back { stack } => {
                if let Some((i, location)) = self.located(stack)
                    && let Some(cue) = location.cue.and_then(|cue| cue.checked_sub(1))
                {
                    return self.go_to(i, cue, time);
                }
            }
            PlaybackCommand::GoTo { stack, cue, .. } => {
                if let Some((i, _)) = self.located(stack) {
                    let mut cues = self.show.cue_stacks[i].cues.iter();
                    if let Some(cue) = cues.position(|other| *other.name == **cue) {
                        return self.go_to(i, cue, time);
                    }
                }
            }
            // These are not for where it is.
            _ => {}
        }
        &[]
    }

    fn located(&self, stack: &str) -> Option<(usize, Location)> {
        let i = self.stack(stack)?;
        Some((i, self.found.stacks[i]?))
    }

    fn set_effect(&mut self, name: &str, change: impl Fn(bool) -> bool, time: f64) {
        if let Some(i) = self.effect(name)
            && let Some((running, since)) = &mut self.found.effects[i]
            && *running != change(*running)
        {
            (*running, *since) = (!*running, time);
        }
    }

    fn go_to(&mut self, stack: usize, cue: usize, time: f64) -> &'a [PlaybackCommand] {
        if let Some(location) = &mut self.found.stacks[stack] {
            *location = Location {
                before: location.cue,
                cue: Some(cue),
                at: time,
                fade: 0.0,
            };
        }
        &self.show.cue_stacks[stack].cues[cue].actions
    }

    /// Has cues follow others, up to a time.
    fn advance(&mut self, until: f64) {
        loop {
            let stacks = 0..self.found.stacks.len();
            let due = stacks.filter_map(|i| Some((i, self.due(i)?)));
            let first = due.min_by(|(_, (a, _)), (_, (b, _))| a.total_cmp(b));
            let Some((stack, (time, cue))) = first else {
                return;
            };
            self.steps += 1;
            if time > until || self.steps > MOST_STEPS {
                return;
            }
            let actions = self.go_to(stack, cue, time);
            self.run(actions, time);
        }
    }

    /// When a stack goes on by itself, and to which cue.
    fn due(&mut self, i: usize) -> Option<(f64, usize)> {
        let location = self.found.stacks[i]?;
        let cue = location.cue?;
        let stack = &self.show.cue_stacks[i];
        let follow = stack.cues[cue].timing.follow.as_ref()?;
        let next = cues::next_cue(stack, location.cue)?;
        let length = *self
            .lengths
            .entry((i, location.before, cue))
            .or_insert_with(|| cues::length(stack, location.before, cue));
        let done = location.at + length;
        let time = match follow {
            Follow::After(seconds) => done + seconds,
            Follow::Beat => {
                let Beats { anchor, per_second } = self.beats;
                let beat = anchor.1 + (done - anchor.0) * per_second;
                // As in `StackState::follow`.
                done + ((beat + 1e-3).floor() + 1.0 - beat) / per_second
            }
        };
        Some((time, next))
    }
}

fn release(location: &mut Location, time: f64, fade: f64) {
    if location.cue.is_some() {
        *location = Location {
            before: location.cue,
            cue: None,
            at: time,
            fade,
        };
    }
}
