//! What the analysis is made from: how loud each band of frequencies is in each frame, and which
//! notes are heard. As librosa does it, where it matters that the numbers are the same as those of
//! the Python that this was first worked out with.

use realfft::RealFftPlanner;

/// Samples per second that songs are analysed at.
pub const RATE: f64 = 44_100.0;
/// Samples from one frame to the next: 11.6 ms.
pub const HOP: usize = 512;
/// Samples in a frame.
pub const N_FFT: usize = 2048;
/// Frames a second.
pub const FRAMES: f64 = RATE / HOP as f64;

/// Bands of the mel scale, from 20 Hz to 16 kHz.
pub const MELS: usize = 96;
const LOWEST: f64 = 20.0;
const HIGHEST: f64 = 16_000.0;

/// How loud each band is, and which notes are heard, in each frame.
pub struct Spectrum {
    /// The power of each band, [frame][band].
    pub mel: Vec<[f32; MELS]>,
    /// The middle frequency of each band, in Hz.
    pub centres: Vec<f64>,
    /// How much of each of the 12 notes there is, [frame][note], from C. Not normalised.
    pub chroma: Vec<[f32; 12]>,
}

impl Spectrum {
    /// Of mono audio at [`RATE`]. `progress` is told how far it is, from 0 to 1.
    pub fn new(samples: &[f32], progress: &mut dyn FnMut(f64)) -> Self {
        let filters = mel_filters();
        let notes = note_bins();
        let window = hann(N_FFT);
        let padded = |i: isize| -> f32 {
            usize::try_from(i - (N_FFT / 2) as isize)
                .ok()
                .and_then(|i| samples.get(i))
                .copied()
                .unwrap_or(0.0)
        };
        let frames = 1 + samples.len() / HOP;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N_FFT);
        let (mut input, mut output) = (fft.make_input_vec(), fft.make_output_vec());
        let mut power = vec![0f32; N_FFT / 2 + 1];
        let (mut mel, mut chroma) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        for t in 0..frames {
            for (i, x) in input.iter_mut().enumerate() {
                *x = padded((t * HOP + i) as isize) * window[i];
            }
            fft.process(&mut input, &mut output)
                .expect("the sizes are right");
            for (p, c) in power.iter_mut().zip(&output) {
                *p = c.norm_sqr();
            }
            let mut bands = [0f32; MELS];
            for (band, (first, weights)) in bands.iter_mut().zip(&filters) {
                *band = weights
                    .iter()
                    .zip(&power[*first..])
                    .map(|(w, p)| w * p)
                    .sum();
            }
            let mut found = [0f32; 12];
            for (bin, note) in &notes {
                found[*note] += power[*bin].sqrt();
            }
            mel.push(bands);
            chroma.push(found);
            if t % 2048 == 0 {
                progress(t as f64 / frames as f64);
            }
        }
        Self {
            mel,
            centres: mel_frequencies(MELS, LOWEST, HIGHEST),
            chroma,
        }
    }

    /// The power of the bands whose middles are from `low` up to `high` Hz, in each frame.
    pub fn band(&self, low: f64, high: f64) -> Vec<f64> {
        let bands: Vec<usize> = (0..MELS)
            .filter(|b| self.centres[*b] >= low && self.centres[*b] < high)
            .collect();
        let sum = |frame: &[f32; MELS]| bands.iter().map(|b| f64::from(frame[*b])).sum();
        self.mel.iter().map(sum).collect()
    }
}

/// A periodic Hann window, as scipy's `get_window('hann', n)`.
pub fn hann(n: usize) -> Vec<f32> {
    let pi = std::f64::consts::PI;
    (0..n)
        .map(|i| (0.5 - 0.5 * (2.0 * pi * i as f64 / n as f64).cos()) as f32)
        .collect()
}

fn hz_to_mel(f: f64) -> f64 {
    let (f_sp, min_log_hz) = (200.0 / 3.0, 1000.0);
    if f >= min_log_hz {
        min_log_hz / f_sp + (f / min_log_hz).ln() / (6.4f64.ln() / 27.0)
    } else {
        f / f_sp
    }
}

fn mel_to_hz(m: f64) -> f64 {
    let (f_sp, min_log_hz) = (200.0 / 3.0, 1000.0);
    let min_log_mel = min_log_hz / f_sp;
    if m >= min_log_mel {
        min_log_hz * ((6.4f64.ln() / 27.0) * (m - min_log_mel)).exp()
    } else {
        f_sp * m
    }
}

/// librosa.mel_frequencies.
fn mel_frequencies(n: usize, low: f64, high: f64) -> Vec<f64> {
    let (lo, hi) = (hz_to_mel(low), hz_to_mel(high));
    (0..n)
        .map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (n - 1) as f64))
        .collect()
}

/// librosa.filters.mel with the Slaney scale and norm, as the first bin and the weights from there on.
fn mel_filters() -> Vec<(usize, Vec<f32>)> {
    let bins = N_FFT / 2 + 1;
    let frequency = |bin: usize| bin as f64 * RATE / N_FFT as f64;
    let points = mel_frequencies(MELS + 2, LOWEST, HIGHEST);
    (0..MELS)
        .map(|m| {
            let (lower, upper) = (points[m + 1] - points[m], points[m + 2] - points[m + 1]);
            let norm = 2.0 / (points[m + 2] - points[m]);
            let weight = |bin: usize| {
                let f = frequency(bin);
                ((f - points[m]) / lower)
                    .min((points[m + 2] - f) / upper)
                    .max(0.0)
                    * norm
            };
            let first = (0..bins).find(|b| weight(*b) > 0.0).unwrap_or(bins - 1);
            let weights: Vec<f32> = (first..bins)
                .map(weight)
                .take_while(|w| *w > 0.0)
                .map(|w| w as f32)
                .collect();
            (first, weights)
        })
        .collect()
}

/// The bins of notes from 55 Hz to 5 kHz, and which note each is, from C.
fn note_bins() -> Vec<(usize, usize)> {
    (1..N_FFT / 2)
        .filter_map(|bin| {
            let f = bin as f64 * RATE / N_FFT as f64;
            if !(55.0..5000.0).contains(&f) {
                return None;
            }
            // From A at 440 Hz, which is 9 notes above C.
            let note = (12.0 * (f / 440.0).log2() + 9.0).round() as i64;
            Some((bin, note.rem_euclid(12) as usize))
        })
        .collect()
}

/// The median.
pub fn median(values: &[f64]) -> f64 {
    let mut x = values.to_vec();
    x.sort_by(f64::total_cmp);
    match x.len() {
        0 => 0.0,
        n if n % 2 == 1 => x[n / 2],
        n => (x[n / 2 - 1] + x[n / 2]) / 2.0,
    }
}

/// np.percentile with linear interpolation.
pub fn percentile(values: &[f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut x = values.to_vec();
    x.sort_by(f64::total_cmp);
    let at = q / 100.0 * (x.len() - 1) as f64;
    let (lo, hi) = (at.floor() as usize, at.ceil() as usize);
    x[lo] + (x[hi] - x[lo]) * (at - lo as f64)
}

/// librosa.feature.rms with centred frames padded with zeros.
pub fn rms(samples: &[f32], frame: usize, hop: usize) -> Vec<f64> {
    let frames = 1 + samples.len() / hop;
    (0..frames)
        .map(|t| {
            let start = (t * hop) as isize - (frame / 2) as isize;
            let from = start.max(0) as usize;
            let to = ((start + frame as isize).max(0) as usize).min(samples.len());
            let sum: f64 = samples[from.min(to)..to]
                .iter()
                .map(|x| f64::from(*x).powi(2))
                .sum();
            (sum / frame as f64).sqrt()
        })
        .collect()
}

/// librosa.amplitude_to_db with ref 1, amin 1e-5 and top_db 80.
pub fn amplitude_db(values: &[f64]) -> Vec<f64> {
    let db: Vec<f64> = values.iter().map(|v| 20.0 * v.max(1e-5).log10()).collect();
    let top = db.iter().copied().fold(f64::MIN, f64::max);
    db.into_iter().map(|d| d.max(top - 80.0)).collect()
}

/// librosa.power_to_db with ref 1, amin 1e-10 and top_db 80.
pub fn power_db(values: &[f64]) -> Vec<f64> {
    let db: Vec<f64> = values.iter().map(|v| 10.0 * v.max(1e-10).log10()).collect();
    let top = db.iter().copied().fold(f64::MIN, f64::max);
    db.into_iter().map(|d| d.max(top - 80.0)).collect()
}

/// librosa.util.peak_pick: the frames that are the highest around them, and higher by `delta` than
/// the mean around them, at least `wait` frames apart.
pub fn peak_pick(x: &[f64], around: [usize; 4], delta: f64, wait: usize) -> Vec<usize> {
    let [pre_max, post_max, pre_avg, post_avg] = around;
    let n_all = x.len();
    if n_all == 0 {
        return Vec::new();
    }
    let max = |a: usize, b: usize| x[a..b].iter().copied().fold(f64::MIN, f64::max);
    let mean = |a: usize, b: usize| x[a..b].iter().sum::<f64>() / (b - a) as f64;
    let mut peaks = Vec::new();
    let first = x[0] >= max(0, post_max.min(n_all)) && x[0] >= mean(0, post_avg.min(n_all)) + delta;
    let mut n = if first {
        peaks.push(0);
        wait + 1
    } else {
        1
    };
    while n < n_all {
        if x[n] != max(n.saturating_sub(pre_max), (n + post_max).min(n_all))
            || x[n] < mean(n.saturating_sub(pre_avg), (n + post_avg).min(n_all)) + delta
        {
            n += 1;
            continue;
        }
        peaks.push(n);
        n += wait + 1;
    }
    peaks
}

/// The mean of each window of `width` values around each value.
pub fn smooth(values: &[f64], width: usize) -> Vec<f64> {
    let half = width / 2;
    let mut sums = vec![0.0; values.len() + 1];
    for (i, v) in values.iter().enumerate() {
        sums[i + 1] = sums[i] + v;
    }
    (0..values.len())
        .map(|i| {
            let (from, to) = (i.saturating_sub(half), (i + half + 1).min(values.len()));
            (sums[to] - sums[from]) / (to - from) as f64
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_in_its_band_and_its_chroma() {
        // A at 440 Hz for a second.
        let samples: Vec<f32> = (0..RATE as usize)
            .map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / RATE).sin() as f32)
            .collect();
        let spectrum = Spectrum::new(&samples, &mut |_| {});
        let frame = &spectrum.mel[40];
        let loudest = (0..MELS)
            .max_by(|a, b| frame[*a].total_cmp(&frame[*b]))
            .unwrap();
        assert!(
            (spectrum.centres[loudest] - 440.0).abs() < 40.0,
            "{}",
            spectrum.centres[loudest]
        );
        let notes = &spectrum.chroma[40];
        let note = (0..12)
            .max_by(|a, b| notes[*a].total_cmp(&notes[*b]))
            .unwrap();
        assert_eq!(note, 9);
        assert!(spectrum.band(400.0, 500.0)[40] > 100.0 * spectrum.band(1000.0, 2000.0)[40]);
    }

    #[test]
    fn peaks_are_picked_as_librosa_does() {
        let x = [0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.5, 0.0, 0.0];
        assert_eq!(peak_pick(&x, [1, 1, 1, 1], 0.1, 0), vec![1, 5, 7]);
        assert_eq!(peak_pick(&x, [1, 1, 1, 1], 0.1, 4), vec![1, 7]);
    }
}
