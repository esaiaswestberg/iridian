//! Generates LTC audio, and the ways in which real cables and tape decks spoil it.

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Timecode {
    pub h: u8,
    pub m: u8,
    pub s: u8,
    pub f: u8,
    pub drop: bool,
}

impl Timecode {
    pub fn next(mut self, base: u8) -> Self {
        self.f += 1;
        if self.f == base {
            (self.f, self.s) = (0, self.s + 1);
        }
        if self.s == 60 {
            (self.s, self.m) = (0, self.m + 1);
            // Drop-frame skips the first two labels of every minute except each tenth.
            if self.drop && !self.m.is_multiple_of(10) {
                self.f = 2;
            }
        }
        if self.m == 60 {
            (self.m, self.h) = (0, (self.h + 1) % 24);
        }
        self
    }

    /// The 80-bit LTC word, first bit transmitted in bit 0.
    pub fn encode(self) -> u128 {
        let mut w: u128 = 0;
        let mut put = |at: u32, v: u8| w |= u128::from(v) << at;
        put(0, self.f % 10);
        put(8, self.f / 10);
        put(10, u8::from(self.drop));
        put(16, self.s % 10);
        put(24, self.s / 10);
        put(32, self.m % 10);
        put(40, self.m / 10);
        put(48, self.h % 10);
        put(56, self.h / 10);
        w | SYNC << 64
    }

    /// `None` if the digits are impossible.
    pub fn decode(w: u128) -> Option<Self> {
        let get = |at: u32, bits: u32| ((w >> at) & ((1 << bits) - 1)) as u8;
        let two = |units: u8, tens: u8| (units < 10).then_some(tens * 10 + units);
        let t = Self {
            f: two(get(0, 4), get(8, 2))?,
            s: two(get(16, 4), get(24, 3))?,
            m: two(get(32, 4), get(40, 3))?,
            h: two(get(48, 4), get(56, 2))?,
            drop: get(10, 1) == 1,
        };
        (t.f < 30 && t.s < 60 && t.m < 60 && t.h < 24).then_some(t)
    }
}

/// 0011 1111 1111 1101 in transmission order.
pub const SYNC: u128 = 0b1011_1111_1111_1100;

pub struct Signal {
    pub samples: Vec<f32>,
    /// Every frame, with the sample at which it ends.
    pub truth: Vec<(Timecode, f64)>,
}

pub fn generate(rate: f64, fps: f64, base: u8, drop: bool, seconds: f64, speed: f64) -> Signal {
    // Starts before a minute boundary, to exercise the drop-frame rule.
    let mut t = Timecode {
        h: 1,
        m: 8,
        s: 50,
        f: 0,
        drop,
    };
    let bit = rate / (fps * 80.0 * speed);
    let (mut level, mut truth, mut edges) = (0.5f32, vec![], vec![]);
    let frames = (seconds * fps * speed) as usize;
    let mut at = 0.0;
    for _ in 0..frames {
        let w = t.encode();
        for i in 0..80 {
            edges.push(at);
            if w >> i & 1 == 1 {
                edges.push(at + bit / 2.0);
            }
            at += bit;
        }
        truth.push((t, at));
        t = t.next(base);
    }
    edges.push(at);
    let mut samples = vec![0.0; at as usize + (rate / 10.0) as usize];
    let mut e = 0;
    for (n, s) in samples.iter_mut().enumerate() {
        while e < edges.len() && edges[e] <= n as f64 {
            level = -level;
            e += 1;
        }
        *s = level;
    }
    // LTC edges are not instant, so round them off.
    lowpass(&mut samples, rate, 9000.0);
    Signal { samples, truth }
}

pub fn lowpass(s: &mut [f32], rate: f64, hz: f64) {
    let a = (1.0 - (-std::f64::consts::TAU * hz / rate).exp()) as f32;
    let mut y = 0.0;
    for x in s {
        y += a * (*x - y);
        *x = y;
    }
}

pub struct Rng(pub u64);

impl Rng {
    pub fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn gaussian(&mut self) -> f64 {
        (-2.0 * (1.0 - self.uniform()).ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()
    }
}

/// White noise at a signal-to-noise ratio in dB.
pub fn noise(s: &mut [f32], db: f64, rng: &mut Rng) {
    let rms = (s.iter().map(|x| f64::from(x * x)).sum::<f64>() / s.len() as f64).sqrt();
    let level = rms * 10f64.powf(-db / 20.0);
    for x in s {
        *x += (rng.gaussian() * level) as f32;
    }
}

/// Silences a stretch every two seconds. Returns the first sample after each.
pub fn dropouts(s: &mut [f32], rate: f64, ms: f64) -> Vec<f64> {
    let (every, len) = ((rate * 2.0) as usize, (rate * ms / 1000.0) as usize);
    let mut ends = vec![];
    let mut at = every;
    while at + len + every / 2 < s.len() {
        s[at..at + len].fill(0.0);
        ends.push((at + len) as f64);
        at += every;
    }
    ends
}
