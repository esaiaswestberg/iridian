//! What happens at which time.

use std::sync::Arc;

use serde::Deserialize;

use crate::{Location, playback::PlaybackCommand, transport::TimeInput};

/// A call to `at()` or `between()`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventDeclaration {
    /// What the code knows it as.
    pub name: String,
    pub time: TimeInput,
    /// For `between()`.
    pub end: Option<TimeInput>,
    /// Whether it counts when the transport goes somewhere else without playing it.
    pub chase: bool,
    #[serde(skip)]
    pub actions: EventActions,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

/// What an event does.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventActions {
    /// What the engine does at the start.
    pub commands: Vec<PlaybackCommand>,
    /// What it does at the end.
    pub end_commands: Vec<PlaybackCommand>,
    /// Whether the code has something to do at the start.
    pub calls_code: bool,
    /// Whether the code does everything. Then the commands are what it is expected to say, which is
    /// needed to find out how things are after it.
    pub only_code: bool,
    /// The names of the effects that set what it sets. They run as long as it goes on.
    pub effects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelineEvent {
    pub name: Arc<str>,
    /// In seconds.
    pub time: f64,
    pub end: Option<f64>,
    pub chase: bool,
    pub actions: EventActions,
    /// The positions of its effects.
    pub effects: Vec<usize>,
    pub declared_at: Option<Location>,
}

/// A moment at which something happens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// In seconds.
    pub time: f64,
    /// The position of the event.
    pub event: usize,
    /// Whether this is the end of it.
    pub is_end: bool,
}

/// The events of a show, and ways to find them quickly.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    /// In the order of the code.
    pub events: Vec<TimelineEvent>,
    /// By time.
    points: Vec<Point>,
    /// Events that have an end, by their start, with the latest end of all up to there.
    ranges: Vec<(usize, f64)>,
}

impl Timeline {
    pub fn new(events: Vec<TimelineEvent>) -> Self {
        let mut points = Vec::new();
        let mut ranges = Vec::new();
        for (event, TimelineEvent { time, end, .. }) in events.iter().enumerate() {
            let point = |time, is_end| Point {
                time,
                event,
                is_end,
            };
            points.push(point(*time, false));
            if let Some(end) = end {
                points.push(point(*end, true));
                ranges.push((event, *end));
            }
        }
        // What ends makes way for what starts at the same time. Otherwise, the order is that of the
        // code.
        points.sort_by(|a, b| a.time.total_cmp(&b.time).then(b.is_end.cmp(&a.is_end)));
        ranges.sort_by(|(a, _), (b, _)| events[*a].time.total_cmp(&events[*b].time));
        let mut latest = f64::NEG_INFINITY;
        for (_, end) in &mut ranges {
            latest = latest.max(*end);
            *end = latest;
        }
        Self {
            events,
            points,
            ranges,
        }
    }

    /// What happens after a time and up to another, and at the former itself if that is included.
    pub fn crossed(&self, from: f64, to: f64, including_start: bool) -> &[Point] {
        let start = self.points.partition_point(|point| match including_start {
            true => point.time < from,
            false => point.time <= from,
        });
        let end = self.points.partition_point(|point| point.time <= to);
        &self.points[start..end.max(start)]
    }

    /// What happens up to a time.
    pub fn until(&self, time: f64) -> &[Point] {
        self.crossed(f64::NEG_INFINITY, time, true)
    }

    /// The positions of events that are going on at a time.
    pub fn active(&self, time: f64) -> impl Iterator<Item = usize> {
        let started = self
            .ranges
            .partition_point(|(event, _)| self.events[*event].time <= time);
        let started = self.ranges[..started].iter().rev();
        started
            .take_while(move |(_, latest)| *latest > time)
            .map(|(event, _)| *event)
            .filter(move |event| self.events[*event].end.is_some_and(|end| end > time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline(events: &[(f64, Option<f64>)]) -> Timeline {
        let events = events.iter().map(|(time, end)| TimelineEvent {
            time: *time,
            end: *end,
            chase: true,
            name: "".into(),
            actions: EventActions::default(),
            effects: Vec::new(),
            declared_at: None,
        });
        Timeline::new(events.collect())
    }

    #[test]
    fn points_are_found_once() {
        let timeline = timeline(&[(5.0, None), (1.0, None), (3.0, Some(5.0)), (3.0, None)]);
        let found = |from, to, including| -> Vec<usize> {
            let points = timeline.crossed(from, to, including).iter();
            points.map(|point| point.event).collect()
        };
        assert_eq!(found(0.0, 1.0, false), [1]);
        assert_eq!(found(1.0, 3.0, false), [2, 3]);
        assert_eq!(found(1.0, 3.0, true), [1, 2, 3]);
        assert_eq!(found(3.0, 9.0, false), [2, 0]);
        assert_eq!(found(9.0, 1.0, true), [0; 0]);
        assert_eq!(timeline.until(4.0).len(), 3);
    }

    #[test]
    fn what_is_going_on_is_found() {
        let ranges: Vec<(f64, f64)> = (0..200)
            .map(|i| {
                let start = f64::from(i * 37 % 100);
                (start, start + f64::from(1 + i * 13 % 30))
            })
            .collect();
        let events: Vec<_> = ranges.iter().map(|(a, b)| (*a, Some(*b))).collect();
        let timeline = timeline(&events);
        for time in (-10..280).map(|i| f64::from(i) / 2.0) {
            let mut found: Vec<_> = timeline.active(time).collect();
            found.sort_unstable();
            let expected = ranges.iter().enumerate();
            let expected = expected.filter(|(_, (a, b))| *a <= time && time < *b);
            let expected: Vec<_> = expected.map(|(i, _)| i).collect();
            assert_eq!(found, expected, "{time}");
        }
    }
}
