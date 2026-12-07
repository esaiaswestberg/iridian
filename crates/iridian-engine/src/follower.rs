//! Follows timecode, which is never quite on time and can stop at any moment.

use iridian_core::transport::{ClockSample, ClockSignal};

/// How quickly it adapts, in seconds. What is shorter counts as jitter.
const ADAPT: f64 = 0.3;
/// The slowest and fastest that it can run, compared to usual.
const SPEEDS: (f64, f64) = (0.5, 2.0);
/// How far off a sample can be without meaning that the timecode has jumped, in frames.
const TOLERANCE: f64 = 1.5;
/// Timecode that is this late has dropped out, in seconds and in samples.
const DROPOUT: (f64, f64) = (0.1, 4.0);

/// All times are in seconds.
#[derive(Clone, Debug, Default)]
pub struct Follower {
    /// Nothing until there has been a sample.
    line: Option<Line>,
    /// When the last sample came, and how long it is to the next.
    last: (f64, f64),
    /// A sample that was not where it was expected. One can be wrong, but not two that agree.
    suspect: Option<(f64, f64)>,
    running: bool,
}

/// Where the timecode is at any time.
#[derive(Clone, Copy, Debug)]
struct Line {
    at: f64,
    position: f64,
    speed: f64,
}

impl Line {
    fn position(&self, time: f64) -> f64 {
        self.position + (time - self.at) * self.speed
    }
}

/// What has become of a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was about where it was expected, or it is not trusted yet.
    Smooth,
    /// The timecode is somewhere else now, or has started or stopped.
    Moved,
}

impl Follower {
    /// Takes in a sample from a time.
    pub fn receive(&mut self, at: f64, sample: &ClockSample) -> Outcome {
        let ClockSample {
            position,
            interval,
            frame,
            running,
            ..
        } = *sample;
        // What was late in getting here may come after what was not.
        let since = at - self.last.0;
        if let (Some(line), true, true) = (&mut self.line, self.running, running) {
            if since <= 0.0 {
                return Outcome::Smooth;
            }
            let error = position - line.position(at);
            if error.abs() > TOLERANCE * frame {
                let before = self.suspect.replace((at, position));
                let agrees = before.is_some_and(|(t, p)| {
                    let (time, distance) = (at - t, position - p);
                    (distance - time).abs() < 0.6 * interval + time
                });
                if !agrees {
                    return Outcome::Smooth;
                }
            } else {
                let alpha = 1.0 - (-since / ADAPT).exp();
                let beta = alpha * alpha / (2.0 - alpha);
                let speed = line.speed + beta * error / since;
                *line = Line {
                    at,
                    position: line.position(at) + alpha * error,
                    speed: speed.clamp(SPEEDS.0, SPEEDS.1),
                };
                self.last = (at, interval);
                self.suspect = None;
                return Outcome::Smooth;
            }
        }
        self.line = Some(Line {
            at,
            position,
            speed: if running { 1.0 } else { 0.0 },
        });
        self.last = (at, interval);
        self.suspect = None;
        self.running = running;
        Outcome::Moved
    }

    /// Brings it up to date. Without samples, it goes on for a while and then holds.
    pub fn advance(&mut self, time: f64, freewheel: f64) {
        let Some(line) = &mut self.line else { return };
        let (last, interval) = self.last;
        // Otherwise, it would hold between any two.
        let end = last + freewheel.max(DROPOUT.0.max(DROPOUT.1 * interval));
        if self.running && time > end {
            *line = Line {
                at: end,
                position: line.position(end),
                speed: 0.0,
            };
            self.running = false;
        }
    }

    /// Nothing until there has been a sample.
    pub fn position(&self, time: f64) -> Option<f64> {
        self.line.map(|line| line.position(time).max(0.0))
    }

    /// Whether the position changes.
    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn speed(&self) -> f64 {
        self.line.map_or(0.0, |line| line.speed)
    }

    pub fn signal(&self, time: f64) -> ClockSignal {
        let (last, interval) = self.last;
        match self.running {
            false => ClockSignal::None,
            true if time - last > DROPOUT.0.max(DROPOUT.1 * interval) => ClockSignal::Freewheel,
            true => ClockSignal::Present,
        }
    }
}

#[cfg(test)]
mod tests {
    use iridian_core::transport::ClockSource;

    use super::*;

    const FRAME: f64 = 0.04;

    fn sample(position: f64) -> ClockSample {
        ClockSample {
            source: ClockSource::Mtc,
            position,
            running: true,
            interval: FRAME,
            frame: FRAME,
        }
    }

    /// Numbers from -1 to 1 that look random.
    fn noise(i: usize) -> f64 {
        ((i as f64 * 12.9898).sin() * 43758.5453).fract()
    }

    #[test]
    fn jitter_is_filtered() {
        let mut follower = Follower::default();
        let mut worst: f64 = 0.0;
        for i in 0..1000 {
            let time = i as f64 * FRAME;
            follower.receive(time + 0.01 * noise(i), &sample(100.0 + time));
            if i > 25 {
                worst = worst.max((follower.position(time).unwrap() - 100.0 - time).abs());
            }
        }
        assert!(worst < 0.006, "{worst}");
        assert!(
            (follower.speed() - 1.0).abs() < 0.03,
            "{}",
            follower.speed()
        );
    }

    #[test]
    fn other_speeds_are_followed() {
        for speed in [0.9, 0.999, 1.1] {
            let mut follower = Follower::default();
            for i in 0..500 {
                let time = i as f64 * FRAME;
                follower.receive(time, &sample(time * speed));
                let error = follower.position(time).unwrap() - time * speed;
                assert!(error.abs() < FRAME, "{speed}, {i}: {error}");
            }
            assert!((follower.speed() - speed).abs() < 1e-3);
        }
    }

    #[test]
    fn jumps_are_followed_but_not_single_errors() {
        let mut follower = Follower::default();
        for i in 0..50 {
            follower.receive(i as f64 * FRAME, &sample(i as f64 * FRAME));
        }
        assert_eq!(follower.receive(2.0, &sample(500.0)), Outcome::Smooth);
        assert!((follower.position(2.0).unwrap() - 2.0).abs() < 1e-6);
        // Several at once that were held up somewhere.
        for i in 0..5 {
            let late = sample(2.04 + i as f64 * FRAME);
            assert_eq!(
                follower.receive(2.3 + i as f64 * 1e-4, &late),
                Outcome::Smooth
            );
        }
        assert!((follower.position(2.3).unwrap() - 2.3).abs() < 0.04);
        assert_eq!(follower.receive(2.4, &sample(700.0)), Outcome::Smooth);
        assert_eq!(follower.receive(2.44, &sample(700.04)), Outcome::Moved);
        assert!((follower.position(2.5).unwrap() - 700.1).abs() < 1e-6);
    }

    #[test]
    fn it_freewheels_and_then_holds() {
        let mut follower = Follower::default();
        assert_eq!(follower.position(0.0), None);
        for i in 0..=50 {
            follower.receive(i as f64 * FRAME, &sample(10.0 + i as f64 * FRAME));
        }
        let mut at = |time: f64| {
            follower.advance(time, 1.0);
            let position = follower.position(time).unwrap();
            (position, follower.signal(time), follower.is_running())
        };
        assert_eq!(at(2.1).1, ClockSignal::Present);
        let (position, signal, running) = at(2.9);
        assert!((position - 12.9).abs() < 1e-6);
        assert_eq!((signal, running), (ClockSignal::Freewheel, true));
        for time in [3.1, 10.0] {
            let (position, signal, running) = at(time);
            assert!((position - 13.0).abs() < 1e-6, "{position}");
            assert_eq!((signal, running), (ClockSignal::None, false));
        }
        assert_eq!(follower.receive(11.0, &sample(21.0)), Outcome::Moved);
        assert_eq!(follower.position(11.5), Some(21.5));
    }

    #[test]
    fn it_can_be_told_to_stop_somewhere() {
        let mut follower = Follower::default();
        follower.receive(0.0, &sample(10.0));
        let stopped = ClockSample {
            running: false,
            ..sample(50.0)
        };
        assert_eq!(follower.receive(0.5, &stopped), Outcome::Moved);
        follower.advance(3.0, 1.0);
        assert_eq!(follower.position(3.0), Some(50.0));
        assert_eq!(follower.signal(3.0), ClockSignal::None);
    }
}
