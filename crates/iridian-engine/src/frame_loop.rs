//! Ticks at a steady rate on a real-time thread.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::{Clock, MonotonicClock, make_current_thread_realtime};

/// Frames per second, from 1 to 200.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameRate(f64);

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("the frame rate must be between 1 and 200 Hz, not {0}")]
pub struct InvalidFrameRate(pub f64);

impl FrameRate {
    pub fn new(hz: f64) -> Result<Self, InvalidFrameRate> {
        if (1.0..=200.0).contains(&hz) {
            Ok(Self(hz))
        } else {
            Err(InvalidFrameRate(hz))
        }
    }

    pub fn hz(self) -> f64 {
        self.0
    }

    pub fn period(self) -> Duration {
        Duration::from_secs_f64(1.0 / self.0)
    }
}

impl Default for FrameRate {
    fn default() -> Self {
        Self(44.0)
    }
}

/// One frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    /// Counts up from 0. Frames that were skipped have no number.
    pub number: u64,
    /// When this frame was due, since the loop started. Free of scheduling jitter.
    pub time: Duration,
    /// When the next frame is due.
    pub next: Duration,
}

/// Decides when each frame is due.
///
/// Deadlines are computed from a fixed starting point instead of from the previous frame, so errors
/// do not add up. After falling a whole frame or more behind, it skips to the next deadline rather
/// than running the missed frames in a burst.
pub struct Pacer {
    rate: FrameRate,
    /// When frame 0 of the current rate was due.
    origin: Duration,
    /// The next frame, counted from `origin` and including skipped frames.
    next: u64,
}

impl Pacer {
    pub fn new(rate: FrameRate, start: Duration) -> Self {
        Self {
            rate,
            origin: start,
            next: 0,
        }
    }

    pub fn rate(&self) -> FrameRate {
        self.rate
    }

    /// Changes the rate from the frame after the last one that was waited for.
    pub fn set_rate(&mut self, rate: FrameRate) {
        self.origin = self.deadline(self.next.saturating_sub(1));
        self.next = self.next.min(1);
        self.rate = rate;
    }

    fn deadline(&self, frame: u64) -> Duration {
        self.origin + Duration::from_secs_f64(frame as f64 / self.rate.hz())
    }

    /// Sleeps until the next frame is due. Returns when it was due and how many were skipped.
    pub fn wait(&mut self, clock: &impl Clock) -> (Duration, u64) {
        let behind = clock.now().saturating_sub(self.deadline(self.next));
        let skipped = (behind.as_secs_f64() * self.rate.hz()) as u64;
        self.next += skipped;
        let deadline = self.deadline(self.next);
        self.next += 1;
        clock.sleep_until(deadline);
        (deadline, skipped)
    }
}

/// How precisely the 99th percentile of the time per frame is known.
const STEP: Duration = Duration::from_micros(100);

struct Counters {
    frames: AtomicU64,
    late: AtomicU64,
    skipped: AtomicU64,
    panics: AtomicU64,
    worst_lateness: AtomicU64,
    work: AtomicU64,
    worst_work: AtomicU64,
    /// How many frames took how many steps. The last one has all that took longer.
    steps: [AtomicU64; 512],
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            frames: AtomicU64::default(),
            late: AtomicU64::default(),
            skipped: AtomicU64::default(),
            panics: AtomicU64::default(),
            worst_lateness: AtomicU64::default(),
            work: AtomicU64::default(),
            worst_work: AtomicU64::default(),
            steps: [const { AtomicU64::new(0) }; 512],
        }
    }
}

/// What the loop has done since it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoopStats {
    pub frames: u64,
    /// Frames that started more than a tenth of a period after they were due.
    pub late: u64,
    /// Frames that never ran, because the loop was at least a whole period behind.
    pub skipped: u64,
    /// Frames that panicked. The loop carries on regardless.
    pub panics: u64,
    pub worst_lateness: Duration,
    /// How long computing a frame takes.
    pub average_work: Duration,
    /// All but one frame in a hundred take at most this long, to a tenth of a millisecond.
    pub p99_work: Duration,
    pub worst_work: Duration,
}

impl Counters {
    fn worked(&self, time: Duration) {
        let nanos = time.as_nanos() as u64;
        self.work.fetch_add(nanos, Relaxed);
        self.worst_work.fetch_max(nanos, Relaxed);
        let step = (time.as_nanos() / STEP.as_nanos()) as usize;
        self.steps[step.min(self.steps.len() - 1)].fetch_add(1, Relaxed);
        self.frames.fetch_add(1, Relaxed);
    }

    fn read(&self) -> LoopStats {
        let frames = self.frames.load(Relaxed);
        let worst_work = Duration::from_nanos(self.worst_work.load(Relaxed));
        let mut slower = frames;
        let step = self.steps.iter().position(|count| {
            slower = slower.saturating_sub(count.load(Relaxed));
            slower <= frames / 100
        });
        let p99 = step.map_or(worst_work, |step| STEP * (step as u32 + 1));
        LoopStats {
            frames,
            late: self.late.load(Relaxed),
            skipped: self.skipped.load(Relaxed),
            panics: self.panics.load(Relaxed),
            worst_lateness: Duration::from_nanos(self.worst_lateness.load(Relaxed)),
            average_work: Duration::from_nanos(self.work.load(Relaxed) / frames.max(1)),
            p99_work: p99.min(worst_work),
            worst_work,
        }
    }
}

struct Shared {
    stop: AtomicBool,
    /// The frame rate, as the bits of an `f64`.
    rate: AtomicU64,
    counters: Counters,
}

impl Shared {
    fn new(rate: FrameRate) -> Self {
        Self {
            stop: AtomicBool::new(false),
            rate: AtomicU64::new(rate.hz().to_bits()),
            counters: Counters::default(),
        }
    }

    fn rate(&self) -> FrameRate {
        FrameRate(f64::from_bits(self.rate.load(Relaxed)))
    }

    /// Runs frames until told to stop.
    fn run(
        &self,
        clock: &impl Clock,
        start: Duration,
        realtime: bool,
        mut on_frame: impl FnMut(Tick),
    ) {
        let mut pacer = Pacer::new(self.rate(), start);
        let schedule = |rate: FrameRate| {
            // Without it the loop still works, only less punctually, and that shows in the stats.
            if realtime {
                let _ = make_current_thread_realtime(rate.period());
            }
        };
        schedule(pacer.rate());
        for number in 0.. {
            let rate = self.rate();
            if rate != pacer.rate() {
                pacer.set_rate(rate);
                schedule(rate);
            }
            let (deadline, skipped) = pacer.wait(clock);
            if self.stop.load(Relaxed) {
                return;
            }
            let counters = &self.counters;
            let started = clock.now();
            let lateness = started.saturating_sub(deadline);
            if lateness > rate.period() / 10 {
                counters.late.fetch_add(1, Relaxed);
            }
            counters.skipped.fetch_add(skipped, Relaxed);
            counters
                .worst_lateness
                .fetch_max(lateness.as_nanos() as u64, Relaxed);
            let tick = Tick {
                number,
                time: deadline - start,
                next: deadline - start + rate.period(),
            };
            // A bug in one frame must not stop all output.
            if catch_unwind(AssertUnwindSafe(|| on_frame(tick))).is_err() {
                counters.panics.fetch_add(1, Relaxed);
            }
            counters.worked(clock.now().saturating_sub(started));
        }
    }
}

/// A running frame loop. Stops when dropped.
pub struct FrameLoop {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl FrameLoop {
    /// Calls `on_frame` at the given rate on a new real-time thread.
    pub fn start(rate: FrameRate, on_frame: impl FnMut(Tick) + Send + 'static) -> io::Result<Self> {
        Self::start_from(Instant::now(), rate, on_frame)
    }

    /// Likewise. `epoch`, which must be now, is what the times of ticks count from.
    pub fn start_from(
        epoch: Instant,
        rate: FrameRate,
        on_frame: impl FnMut(Tick) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::new(rate));
        let thread = std::thread::Builder::new().name("engine".into()).spawn({
            let shared = shared.clone();
            move || {
                shared.run(
                    &MonotonicClock::since(epoch),
                    Duration::ZERO,
                    true,
                    on_frame,
                )
            }
        })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Changes the rate without missing a frame.
    pub fn set_rate(&self, rate: FrameRate) {
        self.shared.rate.store(rate.hz().to_bits(), Relaxed);
    }

    pub fn rate(&self) -> FrameRate {
        self.shared.rate()
    }

    pub fn stats(&self) -> LoopStats {
        self.shared.counters.read()
    }
}

impl Drop for FrameLoop {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;

    const MS: Duration = Duration::from_millis(1);

    /// Runs `frames` frames, calling `work` in each.
    fn run(
        clock: &FakeClock,
        rate: f64,
        frames: u64,
        mut work: impl FnMut(&Shared, Tick),
    ) -> (Vec<Tick>, LoopStats) {
        let shared = Shared::new(FrameRate::new(rate).unwrap());
        let mut ticks = Vec::new();
        shared.run(clock, clock.now(), false, |tick| {
            ticks.push(tick);
            if tick.number + 1 == frames {
                shared.stop.store(true, Relaxed);
            }
            work(&shared, tick);
        });
        (ticks, shared.counters.read())
    }

    #[test]
    fn frame_rates_outside_the_range_are_rejected() {
        assert_eq!(FrameRate::default().hz(), 44.0);
        for hz in [0.0, 0.9, 200.1, -1.0, f64::NAN, f64::INFINITY] {
            assert!(FrameRate::new(hz).is_err(), "{hz}");
        }
    }

    #[test]
    fn frames_never_drift() {
        let clock = FakeClock::new();
        clock.set_oversleep(Duration::from_micros(700));
        // An hour, with every frame waking late and then taking 5 ms.
        let frames = 44 * 3600 + 1;
        let (ticks, stats) = run(&clock, 44.0, frames, |_, _| clock.advance(5 * MS));
        assert_eq!(ticks.last().unwrap().time, Duration::from_secs(3600));
        assert_eq!(stats.frames, frames);
        assert_eq!((stats.late, stats.skipped), (0, 0));
    }

    #[test]
    fn late_frames_are_counted() {
        let clock = FakeClock::new();
        clock.set_oversleep(3 * MS);
        let (_, stats) = run(&clock, 44.0, 10, |_, _| {});
        assert_eq!((stats.late, stats.skipped), (10, 0));
        assert_eq!(stats.worst_lateness, 3 * MS);
    }

    #[test]
    fn the_time_that_frames_take_is_measured() {
        let clock = FakeClock::new();
        let (_, stats) = run(&clock, 44.0, 200, |_, tick| {
            clock.advance(if tick.number % 100 == 7 { 11 } else { 1 } * MS);
        });
        assert_eq!(stats.average_work, Duration::from_micros(1100));
        assert_eq!(stats.p99_work, Duration::from_micros(1100));
        assert_eq!(stats.worst_work, 11 * MS);
    }

    #[test]
    fn a_stall_skips_frames_instead_of_bursting() {
        let clock = FakeClock::new();
        let (ticks, stats) = run(&clock, 100.0, 5, |_, tick| {
            if tick.number == 1 {
                clock.advance(35 * MS);
            }
        });
        let times: Vec<_> = ticks.iter().map(|t| t.time.as_millis()).collect();
        // The frames due at 20 and 30 ms are lost. The one at 40 ms started 5 ms late.
        assert_eq!(times, [0, 10, 40, 50, 60]);
        assert_eq!((stats.late, stats.skipped), (1, 2));
    }

    #[test]
    fn the_rate_can_change_while_running() {
        let clock = FakeClock::new();
        let (ticks, _) = run(&clock, 100.0, 6, |shared, tick| {
            if tick.number == 2 {
                shared.rate.store(50f64.to_bits(), Relaxed);
            }
        });
        let times: Vec<_> = ticks.iter().map(|t| t.time.as_millis()).collect();
        assert_eq!(times, [0, 10, 20, 40, 60, 80]);
    }

    #[test]
    fn a_panic_does_not_stop_the_loop() {
        let clock = FakeClock::new();
        let (ticks, stats) = run(&clock, 44.0, 5, |_, tick| assert_ne!(tick.number, 2));
        assert_eq!(ticks.len(), 5);
        assert_eq!((stats.frames, stats.panics), (5, 1));
    }

    #[test]
    fn runs_in_real_time_until_dropped() {
        let count = Arc::new(AtomicU64::new(0));
        let frames = FrameLoop::start(FrameRate::new(100.0).unwrap(), {
            let count = count.clone();
            move |_| {
                count.fetch_add(1, Relaxed);
            }
        })
        .unwrap();
        std::thread::sleep(200 * MS);
        drop(frames);
        let ran = count.load(Relaxed);
        assert!(ran >= 5, "only {ran} frames");
        std::thread::sleep(50 * MS);
        assert_eq!(count.load(Relaxed), ran);
    }
}
