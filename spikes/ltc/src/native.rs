//! An LTC decoder in plain Rust.
//!
//! LTC is biphase-mark code: the level flips at every bit boundary, and again mid-bit for a 1. So a
//! long gap between flips is a 0, and two short gaps are a 1.

use crate::signal::{SYNC, Timecode};

pub struct Decoder {
    smooth: f32,
    smoothing: f32,
    decay: f32,
    peak: f32,
    trough: f32,
    high: bool,
    position: u64,
    last_flip: u64,
    /// The estimated length of a bit, in samples.
    bit: f64,
    /// The first half of a 1 has been seen.
    half: bool,
    word: u128,
    count: u32,
}

impl Decoder {
    pub fn new(rate: f64) -> Self {
        Self {
            smooth: 0.0,
            smoothing: (1.0 - (-std::f64::consts::TAU * 8000.0 / rate).exp()) as f32,
            decay: (-1.0 / (rate * 0.01)).exp() as f32,
            peak: 0.0,
            trough: 0.0,
            high: false,
            position: 0,
            last_flip: 0,
            bit: rate / 2160.0,
            half: false,
            word: 0,
            count: 0,
        }
    }

    pub fn push(&mut self, samples: &[f32], mut found: impl FnMut(Timecode)) {
        for &x in samples {
            self.position += 1;
            self.smooth += self.smoothing * (x - self.smooth);
            let x = self.smooth;
            // Follow the signal's envelope, so that its level and any DC offset do not matter.
            let middle = (self.peak + self.trough) / 2.0;
            self.peak = x.max(middle + (self.peak - middle) * self.decay);
            self.trough = x.min(middle + (self.trough - middle) * self.decay);
            let swing = self.peak - self.trough;
            if swing < 0.0005 {
                continue;
            }
            // The margin keeps noise from causing extra flips.
            let margin = swing * 0.15;
            let flipped = if self.high {
                x < middle - margin
            } else {
                x > middle + margin
            };
            if flipped {
                self.high = !self.high;
                let gap = (self.position - self.last_flip) as f64;
                self.last_flip = self.position;
                self.flip(gap, &mut found);
            }
        }
    }

    fn flip(&mut self, gap: f64, found: &mut impl FnMut(Timecode)) {
        if gap > self.bit * 4.0 {
            (self.half, self.count) = (false, 0);
            return;
        }
        let long = gap > self.bit * 0.75;
        let seen = if long { gap } else { gap * 2.0 };
        self.bit += (seen - self.bit) * 0.05;
        let one = match (long, self.half) {
            (true, false) => false,
            (false, true) => true,
            (false, false) => {
                self.half = true;
                return;
            }
            (true, true) => {
                // A lone half-bit: a flip was missed or imagined, so start this word again.
                (self.half, self.count) = (false, 0);
                return;
            }
        };
        self.half = false;
        self.word = self.word >> 1 | u128::from(one) << 79;
        self.count += 1;
        if self.word >> 64 == SYNC {
            if self.count >= 80
                && let Some(t) = Timecode::decode(self.word)
            {
                found(t);
            }
            self.count = 0;
        }
    }
}
