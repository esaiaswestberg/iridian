//! Spike #6: libltc or a native Rust decoder for LTC?

mod libltc;
mod native;
mod signal;

use std::{collections::HashMap, time::Instant};

use signal::{Rng, Signal, Timecode, dropouts, generate, lowpass, noise};

/// A typical audio buffer.
const CHUNK: usize = 256;

struct Outcome {
    good: f64,
    wrong: usize,
    /// Wrong frames left after requiring each to follow from the one before.
    wrong_checked: usize,
    latency_ms: f64,
    relock_ms: f64,
    speed: f64,
}

fn run(
    s: &Signal,
    rate: f64,
    base: u8,
    ends: &[f64],
    mut push: impl FnMut(&[f32], &mut dyn FnMut(Timecode)),
) -> Outcome {
    let truth: HashMap<Timecode, f64> = s.truth.iter().copied().collect();
    let frame = s.truth[1].1 - s.truth[0].1;
    let (mut seen, mut good_at, mut wrong, mut wrong_checked) = (HashMap::new(), vec![], 0, 0);
    let mut latency = vec![];
    let mut previous: Option<Timecode> = None;
    let start = Instant::now();
    let mut found = vec![];
    for (i, chunk) in s.samples.chunks(CHUNK).enumerate() {
        let now = (i * CHUNK + chunk.len()) as f64;
        push(chunk, &mut |t| found.push((t, now)));
    }
    let elapsed = start.elapsed().as_secs_f64();
    for (t, now) in found {
        // Right if this timecode really ended within the last two frames.
        match truth.get(&t) {
            Some(&end) if now >= end - 2.0 && now - end < frame * 2.0 => {
                seen.insert(t, ());
                good_at.push(now);
                latency.push(now - end);
            }
            _ => {
                wrong += 1;
                wrong_checked += usize::from(previous.is_some_and(|p| p.next(base) == t));
            }
        }
        previous = Some(t);
    }
    let relocks: Vec<f64> = ends
        .iter()
        .filter_map(|e| good_at.iter().find(|g| **g > *e).map(|g| g - e))
        .collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64 / rate * 1e3;
    Outcome {
        good: seen.len() as f64 / s.truth.len() as f64 * 100.0,
        wrong,
        wrong_checked,
        latency_ms: mean(&latency),
        relock_ms: mean(&relocks),
        speed: s.samples.len() as f64 / rate / elapsed,
    }
}

fn compare(label: &str, s: &Signal, rate: f64, fps: f64, base: u8, ends: &[f64]) {
    let mut n = native::Decoder::new(rate);
    let mut l = libltc::Decoder::new(rate, fps);
    let a = run(s, rate, base, ends, |c, f| n.push(c, f));
    let b = run(s, rate, base, ends, |c, f| l.push(c, f));
    let show = |o: &Outcome| {
        let relock = if o.relock_ms.is_nan() {
            "     -".into()
        } else {
            format!("{:6.1}", o.relock_ms)
        };
        format!(
            "{:6.2}% {:>4} {:>3} {:6.2} {relock} {:>6.0}x",
            o.good, o.wrong, o.wrong_checked, o.latency_ms, o.speed
        )
    };
    println!("{label:<34}| {} | {}", show(&a), show(&b));
}

fn main() {
    println!("{:<34}| {:^41} | {:^41}", "", "native Rust", "libltc");
    let head = "right   wrong chk  delay  relock   speed";
    println!("{:<34}| {head:<41} | {head}", "signal (60 s)");
    let rates = [
        ("24", 24.0, 24, false),
        ("25", 25.0, 25, false),
        ("29.97 drop", 30000.0 / 1001.0, 30, true),
        ("30", 30.0, 30, false),
    ];
    for (name, fps, base, drop) in rates {
        for rate in [44100.0, 48000.0] {
            let s = generate(rate, fps, base, drop, 60.0, 1.0);
            compare(
                &format!("{name} fps, {} kHz", rate / 1000.0),
                &s,
                rate,
                fps,
                base,
                &[],
            );
        }
    }
    let (rate, fps) = (48000.0, 25.0);
    let clean = || generate(rate, fps, 25, false, 60.0, 1.0);
    let test = |label: &str, change: &dyn Fn(&mut Vec<f32>) -> Vec<f64>| {
        let mut s = clean();
        let ends = change(&mut s.samples);
        compare(label, &s, rate, fps, 25, &ends);
    };
    for db in [30.0, 20.0, 15.0, 12.0, 10.0, 8.0, 6.0] {
        test(&format!("noise, {db} dB SNR"), &|s| {
            noise(s, db, &mut Rng(42));
            vec![]
        });
    }
    for db in [-20.0f32, -40.0, -55.0] {
        test(&format!("quiet, {db} dB"), &|s| {
            s.iter_mut().for_each(|x| *x *= 10f32.powf(db / 20.0));
            noise(s, 40.0, &mut Rng(7));
            vec![]
        });
    }
    test("clipped, x20", &|s| {
        s.iter_mut().for_each(|x| *x = (*x * 20.0).clamp(-1.0, 1.0));
        vec![]
    });
    test("inverted", &|s| {
        s.iter_mut().for_each(|x| *x = -*x);
        vec![]
    });
    test("DC offset + 50 Hz hum at half level", &|s| {
        for (i, x) in s.iter_mut().enumerate() {
            *x = *x * 0.5 + 0.2 + 0.25 * (i as f32 * std::f32::consts::TAU * 50.0 / 48000.0).sin();
        }
        vec![]
    });
    for hz in [4000.0, 2500.0, 1500.0] {
        test(&format!("dull cable, {hz} Hz low-pass"), &|s| {
            lowpass(s, rate, hz);
            vec![]
        });
    }
    for ms in [5.0, 50.0, 500.0] {
        test(&format!("{ms} ms dropout every 2 s"), &|s| {
            dropouts(s, rate, ms)
        });
    }
    test("only noise, no timecode", &|s| {
        s.fill(0.5);
        let mut r = Rng(3);
        s.iter_mut().for_each(|x| *x = (r.uniform() - 0.5) as f32);
        vec![]
    });
    for speed in [0.5, 0.9, 1.1, 2.0] {
        let s = generate(rate, fps, 25, false, 60.0, speed);
        compare(&format!("played at {speed}x"), &s, rate, fps, 25, &[]);
    }
}
