//! Turns time into beats.

use std::collections::VecDeque;

use iridian_core::{playback::DEFAULT_BPM, transport::TempoSource};

/// The slowest and fastest tempo.
const RANGE: (f64, f64) = (1.0, 999.0);
/// Taps that are further apart have nothing to do with each other, in seconds.
const LONGEST_GAP: f64 = 2.0;
/// How many taps the tempo follows from at most.
const MOST_TAPS: usize = 8;
/// How far a tap can be off, in beats, before it is the start of another tempo.
const TOLERANCE: f64 = 0.35;

/// A source that says nothing for this long is not there, in seconds.
const SILENCE: f64 = 1.0;

/// Counts beats. All times are in seconds.
#[derive(Clone, Debug)]
pub struct Tempo {
    bpm: f64,
    /// A time and the beat at that time. All others follow from it.
    anchor: (f64, f64),
    taps: VecDeque<f64>,
    /// What the code says, and what is used instead if that was changed since.
    declared: TempoSource,
    source: TempoSource,
    /// Whether the source says what the tempo is.
    locked: bool,
    /// When it last did.
    heard: f64,
}

impl Default for Tempo {
    fn default() -> Self {
        Self {
            bpm: DEFAULT_BPM,
            anchor: (0.0, 0.0),
            taps: VecDeque::new(),
            declared: TempoSource::default(),
            source: TempoSource::default(),
            locked: false,
            heard: 0.0,
        }
    }
}

impl Tempo {
    /// Starts to use what another version of the code says.
    pub fn declare(&mut self, source: TempoSource) {
        if std::mem::replace(&mut self.declared, source) != source {
            self.set_source(source);
        }
    }

    pub fn source(&self) -> TempoSource {
        self.source
    }

    pub fn set_source(&mut self, source: TempoSource) {
        self.source = source;
        self.locked = false;
    }

    /// Its source says how fast it is from a time on, and which beat there is if that is known.
    /// Nothing else has an effect as long as it does.
    pub fn lock(&mut self, time: f64, bpm: f64, beat: Option<f64>) {
        self.locked = true;
        self.heard = time;
        self.taps.clear();
        self.anchor = (time, beat.unwrap_or_else(|| self.beat(time)));
        self.bpm = bpm.clamp(RANGE.0, RANGE.1);
    }

    /// Carries on by itself if there is nothing from its source any more.
    pub fn check(&mut self, time: f64) {
        if time - self.heard > SILENCE {
            self.locked = false;
        }
    }

    pub fn unlock(&mut self) {
        self.locked = false;
    }

    pub fn bpm(&self) -> f64 {
        self.bpm
    }

    /// How many beats there have been by a time.
    pub fn beat(&self, time: f64) -> f64 {
        let (from, beat) = self.anchor;
        beat + (time - from) * self.bpm / 60.0
    }

    /// Changes the tempo from a time on. The beat goes on from where it is.
    pub fn set_bpm(&mut self, bpm: f64, time: f64) {
        if bpm.is_nan() || self.locked {
            return;
        }
        let bpm = bpm.clamp(RANGE.0, RANGE.1);
        if bpm != self.bpm {
            self.anchor = (time, self.beat(time));
            self.bpm = bpm;
        }
    }

    /// There is a beat at this time. From the second one, taps say what the tempo is as well.
    pub fn tap(&mut self, time: f64) {
        if self.locked {
            return;
        }
        if let (Some(&first), Some(&last)) = (self.taps.front(), self.taps.back()) {
            let gap = time - last;
            if gap <= 0.0 {
                return;
            }
            let average = (last - first) / (self.taps.len() - 1).max(1) as f64;
            let off = self.taps.len() > 1 && (gap / average - 1.0).abs() > TOLERANCE;
            if gap > LONGEST_GAP {
                self.taps.clear();
            } else if off {
                self.taps.drain(..self.taps.len() - 1);
            }
        }
        self.taps.push_back(time);
        if self.taps.len() > MOST_TAPS {
            self.taps.pop_front();
        }
        let beat = self.beat(time).round();
        if self.taps.len() > 1 {
            self.bpm = average_tempo(&self.taps).clamp(RANGE.0, RANGE.1);
        }
        self.anchor = (time, beat);
    }
}

/// The tempo that fits taps best, in beats per minute. There are at least two.
fn average_tempo(taps: &VecDeque<f64>) -> f64 {
    let count = taps.len() as f64;
    let middle = (count - 1.0) / 2.0;
    let mean = taps.iter().sum::<f64>() / count;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, time) in taps.iter().enumerate() {
        let i = i as f64 - middle;
        a += i * (time - mean);
        b += i * i;
    }
    60.0 * b / a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beat_does_not_jump_when_the_tempo_changes() {
        let mut tempo = Tempo::default();
        assert_eq!(tempo.beat(10.0), 20.0);
        tempo.set_bpm(60.0, 10.0);
        assert_eq!(tempo.beat(10.0), 20.0);
        assert_eq!(tempo.beat(12.0), 22.0);
        tempo.set_bpm(f64::NAN, 12.0);
        tempo.set_bpm(-5.0, 12.0);
        assert_eq!((tempo.bpm(), tempo.beat(12.0)), (1.0, 22.0));
    }

    #[test]
    fn taps_set_the_tempo() {
        let mut tempo = Tempo::default();
        tempo.tap(10.1);
        // One only says when the beat is.
        assert_eq!((tempo.bpm(), tempo.beat(10.1)), (120.0, 20.0));
        tempo.tap(10.7);
        assert!((tempo.bpm() - 100.0).abs() < 1e-6);
        for (i, off) in [0.01, -0.01, 0.0, 0.02, -0.02, 0.0].into_iter().enumerate() {
            tempo.tap(11.3 + i as f64 * 0.6 + off);
        }
        assert!((tempo.bpm() - 100.0).abs() < 1.0, "{}", tempo.bpm());
        assert_eq!(tempo.beat(14.3).fract(), 0.0);

        // Another tempo, right away.
        tempo.tap(14.6);
        assert!((tempo.bpm() - 200.0).abs() < 1e-6, "{}", tempo.bpm());
        // And after a while, only the beat again.
        tempo.tap(20.0);
        assert!((tempo.bpm() - 200.0).abs() < 1e-6, "{}", tempo.bpm());
        assert_eq!(tempo.beat(20.0).fract(), 0.0);
    }
}
