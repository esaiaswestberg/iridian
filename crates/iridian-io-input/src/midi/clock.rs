//! MIDI clock.

use std::collections::VecDeque;

/// How many ticks there are in a beat.
const TICKS_PER_BEAT: f64 = 24.0;
/// How many ticks the tempo follows from.
const MOST_TICKS: usize = 48;
const FEWEST_TICKS: usize = 7;
/// How far a tick can be from where it is expected, in ticks. If two in a row are further, the tempo has
/// changed.
const TOLERANCE: f64 = 0.25;
/// Ticks that are further apart have nothing to do with each other, in seconds.
const LONGEST_GAP: f64 = 0.5;

/// Finds the tempo in ticks that are not exactly on time. All times are in seconds.
#[derive(Debug, Default)]
pub struct MidiClock {
    /// When the last ticks were.
    ticks: VecDeque<f64>,
    /// How many ticks there have been since the start, once that is known.
    count: Option<f64>,
    /// Where it has stopped, and goes on from.
    stopped: f64,
    /// What the next tick is.
    next: Option<f64>,
    /// How many ticks in a row are too early, if negative, or too late.
    off: i32,
}

/// What is known after a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockTempo {
    /// When the tick was, without jitter.
    pub time: f64,
    pub bpm: f64,
    /// How many beats there have been since the start, if it is known when that was.
    pub beat: Option<f64>,
}

impl MidiClock {
    /// Takes a message that has come at a time.
    pub fn receive(&mut self, time: f64, message: &[u8]) -> Option<ClockTempo> {
        match *message {
            [0xF8] => return self.tick(time),
            [0xFA] => self.next = Some(0.0),
            [0xFB] => self.next = Some(self.stopped),
            [0xFC] => self.stopped = self.next.or(self.count.map(|c| c + 1.0)).unwrap_or(0.0),
            [0xF2, low, high] => {
                // In sixteenths.
                self.stopped = f64::from(u16::from(high) << 7 | u16::from(low)) * 6.0;
            }
            _ => {}
        }
        None
    }

    fn tick(&mut self, time: f64) -> Option<ClockTempo> {
        self.count = self.next.take().or(self.count.map(|count| count + 1.0));
        let gap = self.ticks.back().map(|last| time - last);
        if gap.is_some_and(|gap| !(0.0..LONGEST_GAP).contains(&gap)) {
            self.ticks.clear();
        }
        if let Some((last, length)) = self.fit() {
            let late = (time - last) / length - 1.0;
            self.off = match (late.abs() > TOLERANCE, late > 0.0) {
                (false, _) => 0,
                (true, true) => self.off.max(0) + 1,
                (true, false) => self.off.min(0) - 1,
            };
            if self.off.abs() >= 2 {
                self.off = 0;
                // Those since it has changed.
                self.ticks.drain(..self.ticks.len().saturating_sub(2));
            }
        }
        self.ticks.push_back(time);
        if self.ticks.len() > MOST_TICKS {
            self.ticks.pop_front();
        }
        let (time, length) = self.fit()?;
        Some(ClockTempo {
            time,
            bpm: 60.0 / (length * TICKS_PER_BEAT),
            beat: self.count.map(|count| count / TICKS_PER_BEAT),
        })
    }

    /// When the last tick should have been, and how long one takes.
    fn fit(&self) -> Option<(f64, f64)> {
        let count = self.ticks.len();
        if count < FEWEST_TICKS {
            return None;
        }
        let middle = (count - 1) as f64 / 2.0;
        let mean = self.ticks.iter().sum::<f64>() / count as f64;
        let (mut a, mut b) = (0.0, 0.0);
        for (i, time) in self.ticks.iter().enumerate() {
            let x = i as f64 - middle;
            a += x * (time - mean);
            b += x * x;
        }
        let length = a / b;
        (length > 0.0).then_some((mean + middle * length, length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: f64 = 60.0 / 128.0 / 24.0;

    /// Between -1 and 1, and always the same.
    fn noise(i: usize) -> f64 {
        ((i as f64 * 12.9898).sin() * 43758.5453).fract()
    }

    #[test]
    fn jitter_is_removed() {
        let mut clock = MidiClock::default();
        assert_eq!(clock.receive(0.0, &[0xFA]), None);
        for i in 0..2000 {
            let exact = i as f64 * LENGTH;
            let Some(found) = clock.receive(exact + 0.002 * noise(i), &[0xF8]) else {
                assert!(i < 6);
                continue;
            };
            assert_eq!(found.beat, Some(i as f64 / 24.0));
            if i > 48 {
                assert!((found.bpm - 128.0).abs() < 1.0, "{found:?}");
                assert!((found.time - exact).abs() < 0.001, "{found:?}");
            }
        }
    }

    #[test]
    fn it_follows_changes() {
        let mut clock = MidiClock::default();
        let mut time = 0.0;
        for i in 0..400 {
            time += match i < 200 {
                true => LENGTH,
                false => LENGTH / 2.0,
            };
            let found = clock.receive(time + 0.0005 * noise(i), &[0xF8]);
            let expected = match i {
                20..200 => 128.0,
                212.. => 256.0,
                _ => continue,
            };
            let found = found.unwrap();
            assert!((found.bpm - expected).abs() < 4.0, "{i}: {found:?}");
            assert_eq!(found.beat, None);
        }
        // It was unplugged.
        assert_eq!(clock.receive(time + 5.0, &[0xF8]), None);
    }

    #[test]
    fn it_starts_stops_and_continues() {
        let mut clock = MidiClock::default();
        let mut time = 0.0;
        let mut ticks = |clock: &mut MidiClock, count| {
            let mut last = None;
            for _ in 0..count {
                time += LENGTH;
                last = clock.receive(time, &[0xF8]);
            }
            last.unwrap().beat
        };
        assert_eq!(ticks(&mut clock, 30), None);
        clock.receive(0.0, &[0xFA]);
        assert_eq!(ticks(&mut clock, 25), Some(1.0));
        clock.receive(0.0, &[0xFC]);
        // The beat goes on.
        assert_eq!(ticks(&mut clock, 48), Some(3.0));
        clock.receive(0.0, &[0xFB]);
        assert_eq!(ticks(&mut clock, 24), Some(2.0));
        clock.receive(0.0, &[0xFC]);
        clock.receive(0.0, &[0xF2, 4, 1]);
        clock.receive(0.0, &[0xFB]);
        assert_eq!(ticks(&mut clock, 1), Some(33.0));
    }
}
