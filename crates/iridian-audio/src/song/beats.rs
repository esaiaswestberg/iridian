//! Where the beats and the first beats of bars are, from how the sound changes.
//!
//! Beats are found by dynamic programming (Ellis, "Beat tracking by dynamic programming", 2007, as in
//! librosa), along a tempo that may change, which is found by Viterbi through an autocorrelation
//! tempogram. Which beat starts a bar is the one that kicks and chord changes fall on most.

use super::spectrum::{FRAMES, Spectrum, median, power_db, smooth};

/// The slowest and fastest tempo looked for, in BPM.
const SLOWEST: f64 = 60.0;
const FASTEST: f64 = 200.0;
/// The tempo that is most likely, before the music says otherwise.
const LIKELY: f64 = 120.0;
/// The highest frequency that beats are found in, in Hz.
const BEAT_BANDS: f64 = 4000.0;
/// How much more the lowest bands count in onsets than the others.
const KICKS: f64 = 1.0;
/// Frames in a window of the tempogram: 8.9 s.
const WINDOW: usize = 768;
/// Frames from one window of the tempogram to the next: 1 s.
const STEP: usize = 86;

/// How much the sound changes in each frame, for finding beats: how much louder bands got.
pub fn onsets(spectrum: &Spectrum) -> Vec<f64> {
    // Below where hats are, which play eighths and sixteenths more than beats.
    let bands: Vec<(f64, Vec<f64>)> = (0..spectrum.centres.len())
        .filter(|b| spectrum.centres[*b] < BEAT_BANDS)
        .map(|b| {
            let weight = if spectrum.centres[b] < 150.0 {
                KICKS
            } else {
                1.0
            };
            let band: Vec<f64> = spectrum.mel.iter().map(|f| f64::from(f[b])).collect();
            (weight, power_db(&band))
        })
        .collect();
    let frames = spectrum.mel.len();
    let mut flux = vec![0.0; frames];
    for (weight, band) in &bands {
        for t in 1..frames {
            flux[t] += weight * (band[t] - band[t - 1]).max(0.0);
        }
    }
    let count: f64 = bands.iter().map(|(weight, _)| weight).sum();
    // Less what goes on anyway, so that loud parts don't have stronger beats than quiet ones.
    let flux: Vec<f64> = flux.iter().map(|f| f / count).collect();
    let around = smooth(&flux, FRAMES as usize);
    flux.iter()
        .zip(around)
        .map(|(f, a)| (f - a).max(0.0))
        .collect()
}

/// The length of a beat in frames, in each frame. Nothing if there is no beat to be heard.
pub fn periods(onsets: &[f64]) -> Option<Vec<f64>> {
    let (shortest, longest) = (
        (60.0 * FRAMES / FASTEST).floor() as usize,
        (60.0 * FRAMES / SLOWEST).ceil() as usize,
    );
    let lags: Vec<usize> = (shortest..=longest).collect();
    let prior: Vec<f64> = lags
        .iter()
        .map(|lag| {
            let octaves = (60.0 * FRAMES / *lag as f64 / LIKELY).log2();
            -0.5 * octaves.powi(2)
        })
        .collect();
    // How well each lag fits each window, as a log likelihood.
    let mut fits: Vec<Vec<f64>> = Vec::new();
    let mut start = 0;
    while start + WINDOW / 2 < onsets.len() || fits.is_empty() {
        let window = &onsets[start..(start + WINDOW).min(onsets.len())];
        let energy: f64 = window.iter().map(|x| x * x).sum();
        if energy <= 0.0 {
            fits.push(prior.clone());
        } else {
            let fit: Vec<f64> = lags
                .iter()
                .zip(&prior)
                .map(|(lag, prior)| {
                    let n = window.len().saturating_sub(*lag);
                    let correlation =
                        (0..n).map(|i| window[i] * window[i + lag]).sum::<f64>() / energy;
                    correlation.max(1e-4).ln() + prior
                })
                .collect();
            fits.push(fit);
        }
        start += STEP;
    }
    if onsets.iter().all(|x| *x <= 0.0) {
        return None;
    }
    // The likeliest way through, where changing tempo costs more the more it changes.
    let change = |a: usize, b: usize| -> f64 {
        let octaves = (lags[a] as f64 / lags[b] as f64).log2().abs();
        if octaves < 0.005 {
            0.0
        } else {
            0.4 + 30.0 * octaves
        }
    };
    let n = lags.len();
    let mut score = fits[0].clone();
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(fits.len());
    for fit in &fits[1..] {
        let mut next = vec![f64::MIN; n];
        let mut best = vec![0; n];
        for b in 0..n {
            // Only nearby lags, and the same, as a tempo changes by a few percent at most at once.
            let near = b.saturating_sub(12)..(b + 13).min(n);
            for a in near {
                let s = score[a] - change(a, b);
                if s > next[b] {
                    (next[b], best[b]) = (s, a);
                }
            }
            next[b] += fit[b];
        }
        score = next;
        from.push(best);
    }
    let mut state = (0..n).max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
    let mut path = vec![state; fits.len()];
    for (i, best) in from.iter().enumerate().rev() {
        state = best[state];
        path[i] = state;
    }
    // A finer lag than whole frames, from the peak around it.
    let lag_of = |window: usize, state: usize| -> f64 {
        let fit = &fits[window];
        if state == 0 || state + 1 >= n {
            return lags[state] as f64;
        }
        let (a, b, c) = (fit[state - 1], fit[state], fit[state + 1]);
        let curve = a - 2.0 * b + c;
        let shift = if curve < 0.0 {
            (0.5 * (a - c) / curve).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        lags[state] as f64 + shift
    };
    let per_window: Vec<f64> = path
        .iter()
        .enumerate()
        .map(|(w, s)| lag_of(w, *s))
        .collect();
    Some(
        (0..onsets.len())
            .map(|t| {
                let w = (t.saturating_sub(WINDOW / 2) / STEP).min(per_window.len() - 1);
                per_window[w]
            })
            .collect(),
    )
}

/// The length of a beat in frames, in each frame, from beats that were found: more exact than the
/// tempogram's whole frames.
pub fn refine(beats: &[usize], frames: usize) -> Option<Vec<f64>> {
    if beats.len() < 8 {
        return None;
    }
    let gaps: Vec<f64> = beats.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let mut next = 0;
    Some(
        (0..frames)
            .map(|t| {
                while next < beats.len() && beats[next] < t {
                    next += 1;
                }
                let middle = next.min(gaps.len() - 1);
                median(&gaps[middle.saturating_sub(8)..(middle + 8).min(gaps.len())])
            })
            .collect(),
    )
}

/// The frames of beats.
pub fn track(onsets: &[f64], periods: &[f64]) -> Vec<usize> {
    let frames = onsets.len();
    let deviation = {
        let mean = onsets.iter().sum::<f64>() / frames as f64;
        (onsets.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / frames as f64).sqrt()
    };
    if deviation <= 0.0 {
        return Vec::new();
    }
    // Onsets near where a beat is expected count, the more the nearer.
    let normal: Vec<f64> = onsets.iter().map(|x| x / deviation).collect();
    let local: Vec<f64> = (0..frames)
        .map(|t| {
            let period = periods[t];
            let reach = period as isize;
            (-reach..=reach)
                .filter_map(|d| {
                    let i = t as isize + d;
                    let x = normal.get(usize::try_from(i).ok()?)?;
                    Some(x * (-0.5 * (d as f64 * 32.0 / period).powi(2)).exp())
                })
                .sum()
        })
        .collect();
    // How firmly the tempo is kept: firmer than librosa's 100, which follows syncopation off the beat.
    let tightness = 1600.0;
    let mut score = vec![0.0; frames];
    let mut back = vec![usize::MAX; frames];
    for t in 0..frames {
        let period = periods[t];
        let (near, far) = (
            (period / 2.0).round() as usize,
            (2.0 * period).round() as usize,
        );
        let mut best = (0.0, usize::MAX);
        let from = t.saturating_sub(far);
        for (before, earlier) in score[from..t.saturating_sub(near)].iter().enumerate() {
            let before = from + before;
            let gap = (t - before) as f64;
            let s = earlier - tightness * (gap / period).ln().powi(2);
            if best.1 == usize::MAX || s > best.0 {
                best = (s, before);
            }
        }
        score[t] = local[t] + best.0.max(0.0);
        back[t] = if best.0 > 0.0 { best.1 } else { usize::MAX };
    }
    // The last beat is the last peak of the score that is not much weaker than the others.
    let peaks: Vec<usize> = (1..frames.saturating_sub(1))
        .filter(|t| score[*t] >= score[t - 1] && score[*t] > score[t + 1])
        .collect();
    let typical = median(&peaks.iter().map(|t| score[*t]).collect::<Vec<_>>());
    let Some(last) = peaks.iter().rev().find(|t| score[**t] >= 0.5 * typical) else {
        return Vec::new();
    };
    let mut beats = vec![*last];
    while let Some(before) = back.get(*beats.last().expect("there is one")).copied() {
        if before == usize::MAX {
            break;
        }
        beats.push(before);
    }
    beats.reverse();
    // Leave out beats at the start and end where nothing is heard, which the tracker guessed.
    let strength = |t: usize| local[t];
    let loud = {
        let all: Vec<f64> = beats.iter().map(|t| strength(*t).powi(2)).collect();
        0.5 * (all.iter().sum::<f64>() / all.len() as f64).sqrt()
    };
    let first = beats.iter().position(|t| strength(*t) >= loud).unwrap_or(0);
    let end = beats
        .iter()
        .rposition(|t| strength(*t) >= loud)
        .map_or(0, |i| i + 1);
    beats[first..end.max(first)].to_vec()
}

/// Whether the beats are eighths, as when hats play them. Which is the beat can't be told from the
/// sound alone, so this is the usual guess: beats faster than 160 BPM are eighths, unless kicks
/// repeat clearly more after one of them than after two.
pub fn too_fast(beats: &[f64], spectrum: &Spectrum) -> bool {
    if beats.len() < 32 {
        return false;
    }
    let gap = median(&beats.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
    if 60.0 / gap < 160.0 {
        return false;
    }
    let low = power_db(&spectrum.band(30.0, 150.0));
    let rises: Vec<f64> = std::iter::once(0.0)
        .chain(low.windows(2).map(|w| (w[1] - w[0]).max(0.0)))
        .collect();
    let correlation = |lag: usize| -> f64 {
        let n = rises.len().saturating_sub(lag);
        // Near the lag, as the tempo wavers.
        (lag.saturating_sub(2)..=lag + 2)
            .map(|lag| {
                (0..n.min(rises.len() - lag))
                    .map(|i| rises[i] * rises[i + lag])
                    .sum::<f64>()
            })
            .fold(f64::MIN, f64::max)
    };
    let lag = (gap * FRAMES).round() as usize;
    let (one, two) = (correlation(lag), correlation(2 * lag));
    two >= 0.95 * one
}

/// For each stretch of beats, which of each four starts a bar: 0 if the first does.
pub fn downbeat_phase(beats: &[f64], spectrum: &Spectrum) -> usize {
    if beats.len() < 8 {
        return 0;
    }
    let frame = |time: f64| ((time * FRAMES).round() as usize).min(spectrum.mel.len() - 1);
    // Kicks: how much louder the lowest bands get at the beat.
    let low = power_db(&spectrum.band(30.0, 150.0));
    let kick = |time: f64| {
        let t = frame(time);
        let (from, to) = (t.saturating_sub(3), (t + 4).min(low.len()));
        let peak = low[t..to].iter().copied().fold(f64::MIN, f64::max);
        let before = low[from..t.max(from + 1)]
            .iter()
            .copied()
            .fold(f64::MAX, f64::min);
        (peak - before).max(0.0)
    };
    // Chord changes: how different the notes of beats are from those of the beats before.
    let notes = |from: f64, to: f64| -> [f64; 12] {
        let mut sum = [0.0; 12];
        let last = frame(to).max(frame(from) + 1).min(spectrum.chroma.len());
        for notes in &spectrum.chroma[frame(from).min(last)..last] {
            for (s, c) in sum.iter_mut().zip(notes) {
                *s += f64::from(*c);
            }
        }
        let norm = sum.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
        sum.map(|x| x / norm)
    };
    // The two beats from each beat on, against the two before it, as chords last longer than a beat.
    let change = |k: usize| -> f64 {
        if k < 2 || k + 2 >= beats.len() {
            return 0.0;
        }
        let (before, after) = (notes(beats[k - 2], beats[k]), notes(beats[k], beats[k + 2]));
        1.0 - before.iter().zip(&after).map(|(a, b)| a * b).sum::<f64>()
    };
    let standard = |values: Vec<f64>| -> Vec<f64> {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        let deviation = (values.iter().map(|x| (x - mean).powi(2)).sum::<f64>()
            / values.len() as f64)
            .sqrt()
            .max(1e-9);
        values.iter().map(|x| (x - mean) / deviation).collect()
    };
    let kicks = standard(beats.iter().map(|t| kick(*t)).collect());
    let changes = standard((0..beats.len()).map(change).collect());
    let mut scores = [0.0; 4];
    for k in 0..beats.len() {
        scores[k % 4] += 0.5 * kicks[k] + changes[k];
    }
    (0..4)
        .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::spectrum::RATE;
    use super::*;

    /// A click on every beat, louder and lower on the first of each bar, at a tempo that may change.
    fn clicks(tempos: &[(f64, usize)]) -> (Vec<f32>, Vec<f64>) {
        let mut beats = vec![1.0];
        for (bpm, count) in tempos {
            for _ in 0..*count {
                beats.push(beats.last().unwrap() + 60.0 / bpm);
            }
        }
        let end = beats.last().unwrap() + 1.0;
        let mut samples = vec![0f32; (end * RATE) as usize];
        for (k, at) in beats.iter().enumerate() {
            let first = k % 4 == 0;
            let (pitch, loud) = if first { (60.0, 0.9) } else { (1000.0, 0.4) };
            let start = (at * RATE) as usize;
            for i in 0..(0.08 * RATE) as usize {
                let t = i as f64 / RATE;
                let sound =
                    loud * (-t * 40.0).exp() * (2.0 * std::f64::consts::PI * pitch * t).sin();
                if let Some(s) = samples.get_mut(start + i) {
                    *s += sound as f32;
                }
            }
        }
        (samples, beats)
    }

    fn found(samples: &[f32]) -> (Vec<f64>, Spectrum) {
        let spectrum = Spectrum::new(samples, &mut |_| {});
        let onsets = onsets(&spectrum);
        let periods = periods(&onsets).unwrap();
        let beats = track(&onsets, &periods)
            .iter()
            .map(|t| *t as f64 / FRAMES)
            .collect();
        (beats, spectrum)
    }

    #[test]
    fn beats_are_found_at_a_steady_tempo() {
        let (samples, expected) = clicks(&[(128.0, 64)]);
        let (beats, spectrum) = found(&samples);
        let near = expected
            .iter()
            .filter(|e| beats.iter().any(|b| (b - *e).abs() < 0.03))
            .count();
        assert!(
            near >= expected.len() - 2,
            "{near} of {}: {beats:?}",
            expected.len()
        );
        let first = beats.iter().position(|b| (b - 1.0).abs() < 0.03).unwrap();
        assert_eq!(downbeat_phase(&beats[first..], &spectrum), 0);
        assert_eq!(downbeat_phase(&beats[first + 1..], &spectrum), 3);
    }

    #[test]
    fn beats_follow_a_change_of_tempo() {
        let (samples, expected) = clicks(&[(100.0, 48), (124.0, 64)]);
        let (beats, _) = found(&samples);
        let near = expected
            .iter()
            .filter(|e| beats.iter().any(|b| (b - *e).abs() < 0.03))
            .count();
        assert!(
            near >= expected.len() - 6,
            "{near} of {}: {beats:?}",
            expected.len()
        );
    }

    #[test]
    fn there_are_no_beats_in_silence() {
        let spectrum = Spectrum::new(&vec![0.0; 5 * RATE as usize], &mut |_| {});
        assert!(periods(&onsets(&spectrum)).is_none());
    }
}
