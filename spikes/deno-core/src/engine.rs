//! A stand-in for the engine thread: a 44 Hz loop that never waits for the script.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 44);

#[derive(Clone, Copy)]
pub struct Frame {
    pub number: u64,
    pub sent: Instant,
}

pub struct Shared {
    /// The latest value of every callback, as f64 bits.
    pub values: Vec<AtomicU64>,
    /// The latest frame the script has finished.
    pub completed: AtomicU64,
    pub stop: AtomicBool,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            values: (0..crate::project::CALLBACKS)
                .map(|_| AtomicU64::new(0))
                .collect(),
            completed: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        })
    }

    pub fn publish(&self, bytes: &[u8], frame: u64) {
        for (slot, b) in self.values.iter().zip(bytes.chunks_exact(8)) {
            slot.store(u64::from_ne_bytes(b.try_into().unwrap()), Relaxed);
        }
        self.completed.store(frame, Release);
    }
}

#[derive(Default)]
pub struct Report {
    pub lateness: Vec<Duration>,
    pub frames: u64,
    /// Frames that had to reuse values more than one frame old.
    pub stale: u64,
}

pub fn run(shared: Arc<Shared>, tx: mpsc::SyncSender<Frame>) -> JoinHandle<Report> {
    std::thread::spawn(move || {
        let mut report = Report::default();
        let start = Instant::now();
        let mut sum = 0.0;
        for number in 1.. {
            let deadline = start + FRAME * number as u32;
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            if shared.stop.load(Relaxed) {
                break;
            }
            report.lateness.push(deadline.elapsed());
            if number > 2 && shared.completed.load(Acquire) + 1 < number {
                report.stale += 1;
            }
            for v in &shared.values {
                sum += f64::from_bits(v.load(Relaxed));
            }
            report.frames = number;
            // Full means the script is still busy: skip it rather than wait.
            let _ = tx.try_send(Frame {
                number,
                sent: Instant::now(),
            });
        }
        std::hint::black_box(sum);
        report
    })
}
