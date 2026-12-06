//! Measures how late frames start, with and without real-time scheduling.
//!
//! ```sh
//! cargo run --release -p iridian-engine --example jitter -- 60
//! ```

use std::{
    hint::black_box,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};

use iridian_engine::{Clock, FrameRate, MonotonicClock, Pacer, make_current_thread_realtime};

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .map_or(10, |s| s.parse().expect("expected a number of seconds"));
    let cores = thread::available_parallelism().unwrap().get();
    println!("{seconds} s per row at 44 Hz, {cores} cores. Times in ms.\n");
    println!("| Thread | Busy threads | p50 | p99 | Max | Late frames |");
    println!("|---|---|---|---|---|---|");
    for busy in [0, cores * 2] {
        let stop = Arc::new(AtomicBool::new(false));
        let load: Vec<_> = (0..busy)
            .map(|_| {
                let stop = stop.clone();
                thread::spawn(move || work(&stop))
            })
            .collect();
        for realtime in [false, true] {
            let mut late = thread::spawn(move || measure(seconds, realtime))
                .join()
                .unwrap();
            late.sort();
            let period = FrameRate::default().period();
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            println!(
                "| {} | {busy} | {:.3} | {:.3} | {:.3} | {} of {} |",
                if realtime { "Real-time" } else { "Ordinary" },
                ms(late[late.len() / 2]),
                ms(late[late.len() * 99 / 100]),
                ms(late[late.len() - 1]),
                late.iter().filter(|l| **l > period / 10).count(),
                late.len(),
            );
        }
        stop.store(true, Relaxed);
        for thread in load {
            thread.join().unwrap();
        }
    }
}

fn measure(seconds: u64, realtime: bool) -> Vec<Duration> {
    let rate = FrameRate::default();
    if realtime {
        make_current_thread_realtime(rate.period()).expect("no real-time scheduling");
    }
    let clock = MonotonicClock::new();
    let mut pacer = Pacer::new(rate, clock.now());
    (0..(seconds as f64 * rate.hz()) as u64)
        .map(|_| {
            let (deadline, _) = pacer.wait(&clock);
            let late = clock.now().saturating_sub(deadline);
            // About what a large show costs per frame.
            let busy_until = clock.now() + Duration::from_micros(500);
            while clock.now() < busy_until {}
            late
        })
        .collect()
}

/// Keeps a core and the allocator busy.
fn work(stop: &AtomicBool) {
    let mut x = 1u64;
    while !stop.load(Relaxed) {
        let mut block = vec![0u64; 1 << 16];
        for slot in &mut block {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            *slot = x;
        }
        black_box(block);
    }
}
