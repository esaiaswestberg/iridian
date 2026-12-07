//! Linear timecode, which is timecode as sound.
//!
//! It is biphase-mark code: the level flips at every bit boundary, and again mid-bit for a 1. So a long
//! gap between flips is a 0, and two short gaps are a 1.

use iridian_core::timecode::{Timecode, TimecodeRate};

/// The end of every frame: 0011 1111 1111 1101, the first bit being the lowest.
const SYNC: u128 = 0b1011_1111_1111_1100;

/// Finds timecode in sound.
pub struct LtcDecoder {
    bits: Bits,
    sample_rate: f64,
    /// Nothing until it is known.
    rate: Option<TimecodeRate>,
    last: Option<Digits>,
    /// How many samples ago that was.
    since: u64,
}

/// Those whose numbers are not dropped.
const RATES: [TimecodeRate; 3] = [TimecodeRate::F24, TimecodeRate::F25, TimecodeRate::F30];

impl LtcDecoder {
    /// `sample_rate` is in samples per second.
    pub fn new(sample_rate: f64) -> Self {
        Self {
            bits: Bits::new(sample_rate),
            sample_rate,
            rate: None,
            last: None,
            since: 0,
        }
    }

    /// Takes in samples. `found` gets the timecode of every frame that ends in them, and how many
    /// samples from the start it ends.
    pub fn push(&mut self, samples: &[f32], mut found: impl FnMut(Timecode, usize)) {
        for (i, sample) in samples.iter().enumerate() {
            self.since += 1;
            let frame = self.bits.push(*sample).and_then(Digits::decode);
            if let Some(timecode) = frame.and_then(|frame| self.frame(frame)) {
                found(timecode, i);
            }
        }
    }

    /// One that does not follow from the one before may be wrong.
    fn frame(&mut self, digits: Digits) -> Option<Timecode> {
        let since = std::mem::take(&mut self.since);
        let before = self.last.replace(digits)?;
        let rates = match digits.drop {
            true => vec![TimecodeRate::F2997Drop],
            // At the end of a second, there is only one that fits.
            false => {
                let likely = self.rate.filter(|rate| RATES.contains(rate));
                let likely = likely.unwrap_or_else(|| {
                    let fps = self.sample_rate / since as f64;
                    let error = |rate: &TimecodeRate| (rate.fps() - fps).abs();
                    let order = |a: &_, b: &_| error(a).total_cmp(&error(b));
                    RATES.into_iter().min_by(order).unwrap_or_default()
                });
                std::iter::once(likely).chain(RATES).collect()
            }
        };
        let rate = rates.into_iter().find(|rate| {
            let number = |digits: Digits| Some(digits.timecode(*rate)?.frame());
            number(before).is_some_and(|before| number(digits) == Some(before + 1))
        })?;
        self.rate = Some(rate);
        digits.timecode(rate)
    }
}

/// What a frame says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Digits {
    hours: u8,
    minutes: u8,
    seconds: u8,
    frames: u8,
    /// Whether numbers are dropped.
    drop: bool,
}

impl Digits {
    /// Nothing if it makes no sense.
    fn decode(word: u128) -> Option<Self> {
        let get = |at: u32, bits: u32| ((word >> at) & ((1 << bits) - 1)) as u8;
        let two = |units: u8, tens: u8| (units < 10).then_some(tens * 10 + units);
        Some(Self {
            frames: two(get(0, 4), get(8, 2))?,
            seconds: two(get(16, 4), get(24, 3))?,
            minutes: two(get(32, 4), get(40, 3))?,
            hours: two(get(48, 4), get(56, 2))?,
            drop: get(10, 1) == 1,
        })
    }

    fn timecode(self, rate: TimecodeRate) -> Option<Timecode> {
        Timecode::new(rate, self.hours, self.minutes, self.seconds, self.frames)
    }
}

/// Finds frames, whatever is in them.
struct Bits {
    smooth: f32,
    smoothing: f32,
    decay: f32,
    peak: f32,
    trough: f32,
    high: bool,
    /// How many samples there have been since the level last flipped.
    gap: f64,
    /// The estimated length of a bit, in samples, and how far it can be from that.
    bit: f64,
    limits: (f64, f64),
    /// The first half of a 1 has been seen.
    half: bool,
    word: u128,
    count: u32,
}

impl Bits {
    fn new(rate: f64) -> Self {
        let bit = |fps: f64| rate / (fps * 80.0);
        Self {
            smooth: 0.0,
            smoothing: (1.0 - (-std::f64::consts::TAU * 8000.0 / rate).exp()) as f32,
            decay: (-1.0 / (rate * 0.01)).exp() as f32,
            peak: 0.0,
            trough: 0.0,
            high: false,
            gap: 0.0,
            bit: bit(27.0),
            limits: (bit(70.0), bit(10.0)),
            half: false,
            word: 0,
            count: 0,
        }
    }

    /// Takes a sample. Returns a frame if it has just ended.
    fn push(&mut self, sample: f32) -> Option<u128> {
        self.gap += 1.0;
        self.smooth += self.smoothing * (sample - self.smooth);
        // Follow the signal's envelope, so that its level and any DC offset do not matter.
        let middle = (self.peak + self.trough) / 2.0;
        self.peak = self.smooth.max(middle + (self.peak - middle) * self.decay);
        self.trough = self
            .smooth
            .min(middle + (self.trough - middle) * self.decay);
        let swing = self.peak - self.trough;
        if swing < 0.0005 {
            return None;
        }
        // The margin keeps noise from causing extra flips.
        let margin = swing * 0.15;
        let flipped = match self.high {
            true => self.smooth < middle - margin,
            false => self.smooth > middle + margin,
        };
        if !flipped {
            return None;
        }
        self.high = !self.high;
        self.flip()
    }

    fn flip(&mut self) -> Option<u128> {
        let gap = std::mem::take(&mut self.gap);
        if gap > self.bit * 4.0 {
            (self.half, self.count) = (false, 0);
            return None;
        }
        let long = gap > self.bit * 0.75;
        let seen = if long { gap } else { gap * 2.0 };
        let bit = self.bit + (seen - self.bit) * 0.05;
        // Other sound must not lead it astray.
        self.bit = bit.clamp(self.limits.0, self.limits.1);
        let one = match (long, self.half) {
            (true, false) => false,
            (false, true) => true,
            (false, false) => {
                self.half = true;
                return None;
            }
            (true, true) => {
                // A lone half-bit: a flip was missed or imagined, so start this word again.
                (self.half, self.count) = (false, 0);
                return None;
            }
        };
        self.half = false;
        self.word = (self.word >> 1) | (u128::from(one) << 79);
        self.count += 1;
        if self.word >> 64 != SYNC {
            return None;
        }
        (std::mem::take(&mut self.count) >= 80).then_some(self.word)
    }
}

/// Makes timecode, for tests: the sound, and the sample at which each frame ends.
pub fn generate(
    sample_rate: f64,
    from: Timecode,
    seconds: f64,
    speed: f64,
) -> (Vec<f32>, Vec<(Timecode, f64)>) {
    let fps = from.rate.fps();
    let bit = sample_rate / (fps * 80.0 * speed);
    let (mut frames, mut edges) = (vec![], vec![]);
    let mut at = 0.0;
    for i in 0..(seconds * fps * speed) as usize {
        let timecode = Timecode::of_frame(from.frame() + i as u64, from.rate);
        let word = encode(timecode);
        for i in 0..80 {
            edges.push(at);
            if (word >> i) & 1 == 1 {
                edges.push(at + bit / 2.0);
            }
            at += bit;
        }
        frames.push((timecode, at));
    }
    edges.push(at);
    let mut samples = vec![0.0; at as usize + (sample_rate / 10.0) as usize];
    let (mut level, mut smooth, mut edge) = (0.5f32, 0.0, 0);
    // Edges are not instant.
    let smoothing = (1.0 - (-std::f64::consts::TAU * 9000.0 / sample_rate).exp()) as f32;
    for (n, sample) in samples.iter_mut().enumerate() {
        while edges.get(edge).is_some_and(|edge| *edge <= n as f64) {
            level = -level;
            edge += 1;
        }
        let target = if edge == edges.len() { 0.0 } else { level };
        smooth += smoothing * (target - smooth);
        *sample = smooth;
    }
    (samples, frames)
}

fn encode(timecode: Timecode) -> u128 {
    let mut word = SYNC << 64;
    let mut put = |at: u32, value: u8| word |= u128::from(value) << at;
    put(10, u8::from(timecode.rate == TimecodeRate::F2997Drop));
    let parts = [
        timecode.frames,
        timecode.seconds,
        timecode.minutes,
        timecode.hours,
    ];
    for (i, value) in (0..).zip(parts) {
        put(16 * i, value % 10);
        put(16 * i + 8, value / 10);
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TimecodeRate; 4] = [
        TimecodeRate::F24,
        TimecodeRate::F25,
        TimecodeRate::F2997Drop,
        TimecodeRate::F30,
    ];

    /// Shortly before numbers are dropped.
    fn signal(
        sample_rate: f64,
        rate: TimecodeRate,
        speed: f64,
    ) -> (Vec<f32>, Vec<(Timecode, f64)>) {
        let from = Timecode::new(rate, 1, 8, 50, 0).unwrap();
        generate(sample_rate, from, 20.0, speed)
    }

    /// How many of the frames are found. Those that are must be right, and on time.
    fn check(sample_rate: f64, samples: &[f32], frames: &[(Timecode, f64)]) -> f64 {
        let mut decoder = LtcDecoder::new(sample_rate);
        let mut found = 0;
        for (i, block) in samples.chunks(256).enumerate() {
            decoder.push(block, |timecode, at| {
                let at = (i * 256 + at) as f64;
                let right = frames
                    .iter()
                    .find(|(frame, _)| encode(*frame) == encode(timecode));
                let (_, end) = right.unwrap_or_else(|| panic!("{timecode:?} is wrong"));
                let late = (at - end) / sample_rate;
                assert!((-0.0005..0.0005).contains(&late), "{late}");
                found += 1;
            });
        }
        found as f64 / frames.len() as f64
    }

    /// Between -1 and 1.
    fn noise(seed: &mut u64) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 11) as f32 / (1u64 << 52) as f32 - 1.0
    }

    #[test]
    fn all_frame_rates_are_found() {
        for rate in ALL {
            for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
                let (samples, frames) = signal(sample_rate, rate, 1.0);
                let share = check(sample_rate, &samples, &frames);
                assert!(share > 0.99, "{rate} at {sample_rate}: {share}");
            }
        }
    }

    #[test]
    fn it_can_be_faster_slower_quiet_upside_down_and_noisy() {
        for speed in [0.5, 0.9, 1.1, 2.0] {
            let (samples, frames) = signal(48_000.0, TimecodeRate::F25, speed);
            let share = check(48_000.0, &samples, &frames);
            assert!(share > 0.99, "{speed}: {share}");
        }
        let (samples, frames) = signal(48_000.0, TimecodeRate::F25, 1.0);
        let mut seed = 42;
        let changed = |change: &mut dyn FnMut(f32) -> f32| {
            let samples: Vec<_> = samples.iter().map(|x| change(*x)).collect();
            check(48_000.0, &samples, &frames)
        };
        let noisy = changed(&mut |x| x + 0.15 * noise(&mut seed));
        let quiet = changed(&mut |x| x * 0.01);
        let inverted = changed(&mut |x| -x + 0.3);
        let clipped = changed(&mut |x| (x * 20.0).clamp(-1.0, 1.0));
        for share in [noisy, quiet, inverted, clipped] {
            assert!(share > 0.99, "{noisy} {quiet} {inverted} {clipped}");
        }
    }

    #[test]
    fn it_survives_dropouts() {
        let (mut samples, frames) = signal(48_000.0, TimecodeRate::F25, 1.0);
        for start in (48_000..samples.len() - 5000).step_by(96_000) {
            samples[start..start + 4800].fill(0.0);
        }
        // Each of them takes 100 ms of 2 s, and some frames to be sure again.
        let share = check(48_000.0, &samples, &frames);
        assert!((0.85..0.95).contains(&share), "{share}");
    }

    #[test]
    fn other_sound_is_not_timecode() {
        let mut decoder = LtcDecoder::new(48_000.0);
        let mut seed = 7;
        let samples: Vec<_> = (0..480_000).map(|_| noise(&mut seed)).collect();
        decoder.push(&samples, |timecode, _| panic!("{timecode:?}"));
    }
}
