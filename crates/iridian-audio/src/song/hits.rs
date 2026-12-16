//! When there are hits, and how loud the song and its bands are over time.
//!
//! Kicks, snares and hats are from analyze.py of the first song that was programmed with an analysis,
//! which found them in the drums of separated stems. Here they are found in the mix, which they stand
//! out of less.

use super::spectrum::{
    FRAMES, HOP, N_FFT, RATE, Spectrum, amplitude_db, peak_pick, percentile, power_db, rms, smooth,
};

/// Seconds, at frames.
fn seconds(frame: usize) -> f64 {
    frame as f64 / FRAMES
}

/// How loud the mix is in each frame, in dB.
pub fn loudness(samples: &[f32]) -> Vec<f64> {
    amplitude_db(&rms(samples, N_FFT, HOP))
}

/// Kicks die away: at least this many dB within a fifth of a second of their peak. Bass notes don't.
pub const DIES_AWAY: f64 = 6.0;

/// When something starts that is loud between two frequencies, in seconds. With `dies_away`, only
/// what is that much quieter a fifth of a second later.
pub fn hits(
    spectrum: &Spectrum,
    loudness: &[f64],
    [low, high]: [f64; 2],
    sensitivity: f64,
    gap: f64,
    dies_away: Option<f64>,
) -> Vec<f64> {
    let db = power_db(&spectrum.band(low, high));
    let short = |f: usize| {
        let Some(drop) = dies_away else {
            return true;
        };
        let peak_at = (f..(f + 4).min(db.len()))
            .max_by(|a, b| db[*a].total_cmp(&db[*b]))
            .unwrap_or(f);
        let later = (peak_at + (0.2 * FRAMES) as usize).min(db.len() - 1);
        let lowest = db[peak_at..=later].iter().copied().fold(f64::MAX, f64::min);
        db[peak_at] - lowest >= drop
    };
    let mut strength: Vec<f64> = std::iter::once(0.0)
        .chain(db.windows(2).map(|w| (w[1] - w[0]).max(0.0)))
        .collect();
    let scale = percentile(&strength, 99.5) + 1e-9;
    strength.iter_mut().for_each(|s| *s /= scale);
    let found = peak_pick(
        &strength,
        [3, 3, 10, 10],
        sensitivity,
        (gap * FRAMES) as usize,
    );
    let loudest = loudness.iter().copied().fold(f64::MIN, f64::max);
    found
        .into_iter()
        .filter(|f| loudness[(f + 2).min(loudness.len() - 1)] > loudest - 30.0 && short(*f))
        .map(seconds)
        .collect()
}

/// Big changes of the whole sound, at least a quarter of a second apart.
pub fn accents(onsets: &[f64], loudness: &[f64]) -> Vec<f64> {
    let scale = percentile(onsets, 99.0) + 1e-9;
    let strength: Vec<f64> = onsets.iter().map(|s| s / scale).collect();
    let found = peak_pick(&strength, [8, 8, 40, 40], 0.6, (0.25 * FRAMES) as usize);
    let loudest = loudness.iter().copied().fold(f64::MIN, f64::max);
    found
        .into_iter()
        .filter(|f| {
            strength[*f] >= 0.8 && loudness[(f + 2).min(loudness.len() - 1)] > loudest - 20.0
        })
        .map(seconds)
        .collect()
}

/// Where the sound stops for a moment: at least a fifth of a second 25 dB quieter than the seconds
/// around it. The start of each.
pub fn silences(loudness: &[f64]) -> Vec<f64> {
    let around = smooth(loudness, (4.0 * FRAMES) as usize);
    let shortest = (0.2 * FRAMES) as usize;
    let loudest = loudness.iter().copied().fold(f64::MIN, f64::max);
    let mut found = Vec::new();
    let mut start = None;
    for (t, (level, typical)) in loudness.iter().zip(&around).enumerate() {
        let quiet = *level < typical - 25.0 || *level < loudest - 60.0;
        match (quiet, start) {
            (true, None) => start = Some(t),
            (false, Some(from)) => {
                // Not the silence before the song or after it.
                if t - from >= shortest && from > 0 {
                    found.push(seconds(from));
                }
                start = None;
            }
            _ => {}
        }
    }
    found
}

/// Where the high frequencies rise for at least two seconds, by 6 dB or more, up to a place in `to`.
/// The start of each.
pub fn risers(spectrum: &Spectrum, to: &[f64]) -> Vec<f64> {
    let high = smooth(
        &power_db(&spectrum.band(4000.0, 16_000.0)),
        (0.5 * FRAMES) as usize,
    );
    let step = (0.25 * FRAMES) as usize;
    let mut found = Vec::new();
    for end in to {
        let last = ((end * FRAMES) as usize).min(high.len().saturating_sub(1));
        // Back from the end, for as long as it keeps rising.
        let mut start = last;
        while start >= step && high[start - step] < high[start] - 0.3 {
            start -= step;
        }
        if seconds(last - start) >= 2.0 && high[last] - high[start] >= 6.0 {
            found.push(seconds(start));
        }
    }
    found
}

/// How loud, `LEVELS` times a second, from 0 to 1: 0 is 45 dB below what is loud for it.
pub const LEVELS: f64 = 25.0;

/// Of the mix.
pub fn level(samples: &[f32]) -> Vec<f64> {
    let step = (RATE / LEVELS) as usize;
    scale(amplitude_db(&rms(samples, step * 4, step)))
}

/// Of a band of frequencies.
pub fn band_level(spectrum: &Spectrum, low: f64, high: f64, length: usize) -> Vec<f64> {
    let band = spectrum.band(low, high);
    let per = FRAMES / LEVELS;
    let power: Vec<f64> = (0..length)
        .map(|i| {
            let middle = i as f64 * per;
            let from = (middle - 2.0 * per).max(0.0) as usize;
            let to = ((middle + 2.0 * per) as usize).clamp(from + 1, band.len().max(from + 1));
            band[from.min(band.len())..to.min(band.len())]
                .iter()
                .sum::<f64>()
                / (to - from) as f64
        })
        .collect();
    scale(power_db(&power))
}

fn scale(db: Vec<f64>) -> Vec<f64> {
    let top = percentile(&db, 97.0);
    db.iter()
        .map(|d| ((d - (top - 45.0)) / 45.0).clamp(0.0, 1.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of a frequency at times, each lasting a tenth of a second.
    fn tones(frequency: f64, at: &[f64], seconds: f64) -> Vec<f32> {
        let mut samples = vec![0f32; (seconds * RATE) as usize];
        for start in at {
            for i in 0..(0.1 * RATE) as usize {
                let t = i as f64 / RATE;
                let attack = (t / 0.005).min(1.0);
                let sound =
                    attack * (-t * 30.0).exp() * (2.0 * std::f64::consts::PI * frequency * t).sin();
                samples[(start * RATE) as usize + i] += 0.8 * sound as f32;
            }
        }
        samples
    }

    #[test]
    fn hits_are_found_in_their_band() {
        let kicks = [0.5, 1.0, 1.5, 2.0, 2.5, 3.0];
        let mut samples = tones(60.0, &kicks, 4.0);
        for (s, h) in samples
            .iter_mut()
            .zip(tones(9000.0, &[0.75, 1.75, 2.75], 4.0))
        {
            *s += h;
        }
        let spectrum = Spectrum::new(&samples, &mut |_| {});
        let loud = loudness(&samples);
        let found = hits(&spectrum, &loud, [30.0, 120.0], 0.25, 0.09, Some(DIES_AWAY));
        assert_eq!(found.len(), kicks.len(), "{found:?}");
        for (f, k) in found.iter().zip(kicks) {
            assert!((f - k).abs() < 0.03, "{found:?}");
        }
        let hats = hits(&spectrum, &loud, [7000.0, 16_000.0], 0.3, 0.05, None);
        assert_eq!(hats.len(), 3, "{hats:?}");
    }

    #[test]
    fn silences_and_levels() {
        // Noise, but none from 2 s to 2.5 s.
        let mut seed = 1u32;
        let samples: Vec<f32> = (0..(4.0 * RATE) as usize)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let quiet = (2.0..2.5).contains(&(i as f64 / RATE));
                if quiet {
                    0.0
                } else {
                    (seed as f32 / u32::MAX as f32 - 0.5) * 0.5
                }
            })
            .collect();
        let loud = loudness(&samples);
        let found = silences(&loud);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0] - 2.0).abs() < 0.05, "{found:?}");
        let level = level(&samples);
        assert_eq!(level.len(), 101);
        assert!(level[25] > 0.95, "{}", level[25]);
        assert!(level[56] < 0.2, "{}", level[56]);
    }
}
