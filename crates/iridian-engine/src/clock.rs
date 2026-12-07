//! Where the frame loop gets its time from.

use std::{
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};

/// A monotonic clock, as time since an arbitrary start.
pub trait Clock {
    fn now(&self) -> Duration;
    fn sleep_until(&self, deadline: Duration);
}

/// The system's monotonic clock.
pub struct MonotonicClock(Instant);

impl MonotonicClock {
    pub fn new() -> Self {
        Self::since(Instant::now())
    }

    pub fn since(start: Instant) -> Self {
        Self(start)
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep_until(&self, deadline: Duration) {
        // std adds no slack of its own. On macOS the kernel does not either, for a real-time thread.
        std::thread::sleep(deadline.saturating_sub(self.now()));
    }
}

/// A clock that only moves when told to, or when something sleeps on it.
#[derive(Default)]
pub struct FakeClock {
    nanos: AtomicU64,
    oversleep: AtomicU64,
}

impl FakeClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets time pass, like work that takes `time`.
    pub fn advance(&self, time: Duration) {
        self.nanos.fetch_add(time.as_nanos() as u64, Relaxed);
    }

    /// Makes every sleep end this much too late.
    pub fn set_oversleep(&self, time: Duration) {
        self.oversleep.store(time.as_nanos() as u64, Relaxed);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_nanos(self.nanos.load(Relaxed))
    }

    fn sleep_until(&self, deadline: Duration) {
        let end = deadline.as_nanos() as u64 + self.oversleep.load(Relaxed);
        self.nanos.fetch_max(end, Relaxed);
    }
}
