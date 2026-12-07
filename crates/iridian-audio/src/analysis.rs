//! Finds out what is in sound: how loud it is, at which frequencies, when something starts and how fast
//! the music is.

use std::{collections::VecDeque, f64::consts::TAU, sync::Arc};

use iridian_core::audio::{AudioFeatures, BANDS};
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};

/// How many samples are looked at at once, and how many of them are new, at up to 50 kHz.
const WINDOW: usize = 2048;
const HOP: usize = 512;

/// What people can hear, in Hz.
const RANGE: (f64, f64) = (20.0, 20_000.0);

/// How many narrow bands are put together to find out when something starts.
const GROUP: usize = 5;

/// Two starts are at least this far apart, in seconds.
const SHORTEST_GAP: f64 = 0.06;

/// What is quieter than this is silence.
const SILENCE: f32 = 0.002;

/// How much is looked at to find the tempo, in seconds, and how often.
const MEMORY: f64 = 10.0;
const LEAST: f64 = 4.0;
const INTERVAL: f64 = 0.5;

/// Slower music is taken to be twice as fast, and so on.
const TEMPOS: (f64, f64) = (70.0, 180.0);

/// How regular the music has to be.
const REGULAR: f64 = 0.12;

/// How long after something starts it has the greatest effect, as a part of the window.
const DELAY: f64 = 0.4;

/// How fast the music is at some time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pulse {
    /// In seconds.
    pub time: f64,
    /// In beats per minute.
    pub bpm: f64,
    /// How much of a beat is over, from 0 to 1.
    pub phase: f64,
}

pub struct Analyser {
    /// How many samples there are in a hop.
    hop: usize,
    /// Hops per second.
    hops: f64,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// Which part of which bins each band is made of.
    parts: Vec<Vec<(usize, f32)>>,
    samples: VecDeque<f32>,
    /// How many of them are new.
    new: usize,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    /// How loud each group was before.
    before: Vec<f32>,
    /// How much starts to sound, for every hop.
    starts: VecDeque<f32>,
    /// How long ago there was a start.
    since_start: f64,
    since_pulse: f64,
    features: AudioFeatures,
}

impl Analyser {
    /// `rate` is in samples per second.
    pub fn new(rate: f64) -> Self {
        // As long at any rate.
        let scale = ((rate / 50_000.0).ceil() as usize)
            .max(1)
            .next_power_of_two();
        let (window, hop) = (WINDOW * scale, HOP * scale);
        let fft = RealFftPlanner::new().plan_fft_forward(window);
        let hann = |i: usize| 0.5 - 0.5 * (TAU * i as f64 / window as f64).cos();
        let bin = rate / window as f64;
        let edge = |i: usize| RANGE.0 * (RANGE.1 / RANGE.0).powf(i as f64 / BANDS as f64);
        let parts = (0..BANDS).map(|band| {
            let (from, to) = (edge(band) / bin + 0.5, edge(band + 1) / bin + 0.5);
            let bins = from as usize..=(to as usize).min(window / 2);
            bins.map(|i| {
                let part = to.min(i as f64 + 1.0) - from.max(i as f64);
                (i, part as f32)
            })
            .collect()
        });
        Self {
            hop,
            hops: rate / hop as f64,
            window: (0..window).map(|i| hann(i) as f32).collect(),
            parts: parts.collect(),
            samples: VecDeque::from(vec![0.0; window]),
            new: 0,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            fft,
            before: vec![0.0; BANDS / GROUP],
            starts: VecDeque::new(),
            since_start: 0.0,
            since_pulse: 0.0,
            features: AudioFeatures::default(),
        }
    }

    pub fn features(&self) -> &AudioFeatures {
        &self.features
    }

    /// Takes in samples, the first of which is of a time in seconds. Returns how fast the music is if
    /// that has just been found out.
    pub fn push(&mut self, time: f64, rate: f64, samples: &[f32]) -> Option<Pulse> {
        let mut pulse = None;
        for (i, sample) in samples.iter().enumerate() {
            self.samples.pop_front();
            self.samples.push_back(*sample);
            self.new += 1;
            if self.new == self.hop {
                self.new = 0;
                let now = time + i as f64 / rate;
                pulse = self.analyse(now).or(pulse);
            }
        }
        pulse
    }

    fn analyse(&mut self, now: f64) -> Option<Pulse> {
        let mut square = 0.0;
        let samples = self.samples.iter().zip(&self.window);
        for (out, (sample, weight)) in self.input.iter_mut().zip(samples) {
            square += sample * sample;
            *out = sample * weight;
        }
        let count = self.input.len() as f32;
        self.features.level = (2.0 * square / count).sqrt().min(1.0);
        // It fails only if the lengths are wrong.
        let _ = self.fft.process(&mut self.input, &mut self.output);
        // So that a sine has a power of 1, spread over the bins that it is in.
        let scale = 16.0 / (count * count) / 1.5;
        for (power, parts) in self.features.bands.iter_mut().zip(&self.parts) {
            let sum: f32 = parts
                .iter()
                .map(|(i, part)| self.output[*i].norm_sqr() * part)
                .sum();
            *power = sum * scale;
        }
        self.find_starts();
        self.since_pulse += 1.0 / self.hops;
        if self.since_pulse < INTERVAL {
            return None;
        }
        self.since_pulse = 0.0;
        self.find_pulse(now)
    }

    fn find_starts(&mut self) {
        let mut sum = 0.0;
        for (i, powers) in self.features.bands.chunks(GROUP).enumerate() {
            let power: f32 = powers.iter().sum();
            let loudness = (1000.0 * power.sqrt()).ln_1p();
            let more = (loudness - self.before[i]).max(0.0);
            // Drums and basses are what most music goes by.
            sum += more * if i < 8 { 2.0 } else { 1.0 };
            self.before[i] = loudness;
        }
        self.starts.push_back(sum);
        if self.starts.len() > (MEMORY * self.hops) as usize {
            self.starts.pop_front();
        }
        self.since_start += 1.0 / self.hops;
        // Whether the one before was a peak.
        let recent = self.starts.iter().rev().take((0.7 * self.hops) as usize);
        let recent: Vec<f32> = recent.copied().collect();
        let [after, peak, before, ..] = recent[..] else {
            return;
        };
        let mean = recent.iter().sum::<f32>() / recent.len() as f32;
        let loud = self.features.level > SILENCE;
        if loud
            && peak >= before
            && peak > after
            && peak > 2.0 * mean + 3.0
            && self.since_start > SHORTEST_GAP
        {
            self.since_start = 0.0;
            self.features.onsets += 1;
        }
    }

    fn find_pulse(&mut self, now: f64) -> Option<Pulse> {
        if self.starts.len() < (LEAST * self.hops) as usize || self.features.level < SILENCE {
            return None;
        }
        // What stands out from what is around it.
        let around = (0.3 * self.hops) as usize;
        let mut sums = vec![0.0f64];
        for start in &self.starts {
            sums.push(sums[sums.len() - 1] + f64::from(*start));
        }
        let count = self.starts.len();
        let peaks: Vec<f64> = (0..count)
            .map(|i| {
                let (from, to) = (i.saturating_sub(around), (i + around + 1).min(count));
                let mean = (sums[to] - sums[from]) / (to - from) as f64;
                (f64::from(self.starts[i]) - mean).max(0.0)
            })
            .collect();
        let alike = |lag: usize| -> f64 {
            let products = peaks.iter().zip(&peaks[lag.min(count)..]);
            products.map(|(a, b)| a * b).sum::<f64>() / (count - lag.min(count)).max(1) as f64
        };
        let lags: Vec<f64> = (0..count * 3 / 4).map(alike).collect();
        let mean = peaks.iter().sum::<f64>() / count as f64;
        // How much more alike it is than by chance.
        let total = lags[0] - mean * mean;
        if total <= 0.0 {
            return None;
        }
        let at = |values: &[f64], position: f64| -> Option<f64> {
            let i = position as usize;
            let (a, b) = (values.get(i)?, values.get(i + 1)?);
            Some(a + (b - a) * position.fract())
        };
        // How well a tempo fits, from 0 to about 1.
        let fit = |bpm: f64, beats: usize| -> f64 {
            let beat = 60.0 / bpm * self.hops;
            let found = (1..=beats).map_while(|k| at(&lags, beat * k as f64));
            let found: Vec<f64> = found.collect();
            (found.iter().sum::<f64>() / found.len().max(1) as f64 - mean * mean) / total
        };
        let likely = |bpm: f64| {
            let off = (bpm / 120.0).log2() / 0.9;
            (-0.5 * off * off).exp()
        };
        let best = |candidates: &mut dyn Iterator<Item = f64>, beats: usize| {
            let scored = candidates.map(|bpm| (bpm, fit(bpm, beats) * likely(bpm)));
            scored.max_by(|a, b| a.1.total_cmp(&b.1))
        };
        let steps = |from: f64, to: f64, step: f64| {
            let count = ((to / from).ln() / step) as usize;
            (0..=count).map(move |i| from * (i as f64 * step).exp())
        };
        let (mut bpm, score) = best(&mut steps(TEMPOS.0, TEMPOS.1, 0.005), 4)?;
        // It does not change for no good reason.
        let last = self.features.bpm;
        if last > 0.0
            && let Some((near, other)) = best(&mut steps(last * 0.97, last * 1.03, 0.005), 4)
            && other > 0.8 * score
        {
            bpm = near;
        }
        // Over more beats, it is found more exactly.
        for (beats, range) in [(8, 0.01), (16, 0.004)] {
            if let Some((better, _)) = best(
                &mut steps(bpm * (1.0 - range), bpm * (1.0 + range), range / 20.0),
                beats,
            ) {
                bpm = better;
            }
        }
        if fit(bpm, 4) < REGULAR {
            return None;
        }
        self.features.bpm = bpm;

        let beat = 60.0 / bpm * self.hops;
        let end = (count - 1) as f64;
        let steps = (beat * 4.0) as usize;
        let sum = |ago: f64| -> f64 {
            let beats = (0..).map(|k| (end - ago - beat * f64::from(k), 0.96f64.powi(k)));
            let beats = beats.take_while(|(position, _)| *position >= 0.0);
            beats
                .filter_map(|(position, weight)| Some(at(&peaks, position)? * weight))
                .sum()
        };
        let agos = (0..steps).map(|i| beat * i as f64 / steps as f64);
        let ago = agos.max_by(|a, b| sum(*a).total_cmp(&sum(*b)))?;
        let delay = DELAY * self.input.len() as f64 / self.hop as f64;
        Some(Pulse {
            time: now,
            bpm,
            phase: ((ago + delay) / beat).rem_euclid(1.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn sine(frequency: f64, level: f64, rate: f64) -> Vec<f32> {
        let sample = |i: usize| level * (i as f64 * TAU * frequency / rate).sin();
        (0..rate as usize).map(|i| sample(i) as f32).collect()
    }

    fn analyse(rate: f64, samples: &[f32]) -> Analyser {
        let mut analyser = Analyser::new(rate);
        analyser.push(0.0, rate, samples);
        analyser
    }

    #[test]
    fn the_level_and_bands_of_a_sine_are_found() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for frequency in [60.0, 440.0, 1000.0, 12_000.0] {
                let analyser = analyse(rate, &sine(frequency, 0.5, rate));
                let AudioFeatures { level, bands, .. } = analyser.features();
                assert!((level - 0.5).abs() < 0.02, "{level}");
                let total: f32 = bands.iter().sum();
                assert!((total - 0.25).abs() < 0.03, "{frequency} {total}");
                let place = (frequency / 20.0).log10() / 3.0 * BANDS as f64;
                let near = |i: usize| (i as f64 + 0.5 - place).abs() < 0.1 * BANDS as f64;
                let there: f32 = (0..BANDS).filter(|i| near(*i)).map(|i| bands[i]).sum();
                assert!(there > 0.95 * total, "{frequency}: {there} of {total}");
            }
        }
        let silent = analyse(RATE, &[0.0; 10_000]);
        assert_eq!(*silent.features(), AudioFeatures::default());
    }

    struct Noise(u64);

    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        }
    }

    /// Adds a sound that fades away.
    fn hit(out: &mut [f32], at: f64, fade: f64, sound: &mut dyn FnMut(f64) -> f64) {
        let first = (at * RATE) as usize;
        for (i, out) in out
            .iter_mut()
            .skip(first)
            .take((fade * 5.0 * RATE) as usize)
            .enumerate()
        {
            let time = i as f64 / RATE;
            *out += (sound(time) * (-time / fade).exp()) as f32;
        }
    }

    /// Drums, and a chord that changes every bar.
    fn music(bpm: f64, seconds: f64, first: f64) -> Vec<f32> {
        let mut out = vec![0.0; (seconds * RATE) as usize];
        let mut noise = Noise(12345);
        let beat = 60.0 / bpm;
        for i in 0..((seconds - first) / beat * 2.0) as usize {
            let at = first + i as f64 * beat / 2.0;
            hit(&mut out, at, 0.02, &mut |_| 0.1 * noise.next());
            if i.is_multiple_of(2) {
                hit(&mut out, at, 0.1, &mut |t| 0.5 * (TAU * 55.0 * t).sin());
            }
            if i % 4 == 2 {
                hit(&mut out, at, 0.06, &mut |_| 0.3 * noise.next());
            }
            if i.is_multiple_of(8) {
                let root = [220.0, 174.6, 130.8, 196.0][i / 8 % 4];
                for ratio in [1.0, 1.25, 1.5] {
                    hit(&mut out, at, beat * 4.0, &mut |t| {
                        0.05 * (TAU * root * ratio * t).sin()
                    });
                }
            }
        }
        out
    }

    #[test]
    fn starts_are_found() {
        let mut out = sine(300.0, 0.05, RATE).repeat(4);
        let mut noise = Noise(99);
        let times = [0.5, 1.0, 1.2, 1.4, 2.5, 3.3];
        for at in times {
            hit(&mut out, at, 0.1, &mut |_| 0.3 * noise.next());
        }
        let mut analyser = Analyser::new(RATE);
        let mut found = Vec::new();
        let mut before = 0;
        for (i, block) in out.chunks(512).enumerate() {
            analyser.push(i as f64, RATE, block);
            let onsets = analyser.features().onsets;
            if onsets != before {
                found.push((i + 1) as f64 * 512.0 / RATE);
            }
            before = onsets;
        }
        // The tone itself starts as well.
        found.retain(|at| *at > 0.1);
        assert_eq!(found.len(), times.len(), "{found:?}");
        for (found, at) in found.iter().zip(times) {
            let late = found - at;
            assert!((0.0..0.06).contains(&late), "{late}");
        }
    }

    #[test]
    fn the_tempo_is_found() {
        for bpm in [75.0, 90.0, 100.0, 120.0, 128.0, 140.3, 174.0] {
            let first = 0.3;
            let mut analyser = Analyser::new(RATE);
            let mut count = 0;
            for (i, block) in music(bpm, 20.0, first).chunks(480).enumerate() {
                let time = i as f64 * 0.01;
                let Some(pulse) = analyser.push(time, RATE, block) else {
                    continue;
                };
                count += 1;
                if time < 8.0 {
                    continue;
                }
                let off = (pulse.bpm / bpm - 1.0).abs();
                assert!(off < 0.004, "{bpm} at {time}: {}", pulse.bpm);
                let beats = (pulse.time - first) / 60.0 * bpm - pulse.phase;
                let late = (beats - beats.round()) * 60.0 / bpm;
                assert!(late.abs() < 0.025, "{bpm} at {time}: {late}");
            }
            assert!(count > 25, "{bpm}: {count}");
        }
    }

    #[test]
    fn what_has_no_beat_has_no_tempo() {
        let mut noise = Noise(5);
        let samples: Vec<_> = (0..480_000).map(|_| (0.2 * noise.next()) as f32).collect();
        assert_eq!(analyse(RATE, &samples).features().bpm, 0.0);
        let tone = sine(440.0, 0.5, RATE).repeat(10);
        assert_eq!(analyse(RATE, &tone).features().bpm, 0.0);
    }
}
