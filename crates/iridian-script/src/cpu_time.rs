//! How much a thread has computed, and whether it is waiting for something, as opposed to how long it
//! has existed. A busy machine makes a thread wait for its turn, which takes time but is not the
//! thread's doing.

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub computed: Duration,
    /// For something other than its turn, such as a lock.
    pub waiting: bool,
}

/// A thread whose CPU time can be read from other threads, while it runs.
#[derive(Clone, Copy, Debug)]
pub struct ThreadClock {
    #[cfg(target_os = "macos")]
    port: libc::mach_port_t,
}

impl ThreadClock {
    /// For the current thread, if this platform can tell.
    pub fn current() -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            // SAFETY: Only reads the current thread's port. It needs no reference of its own, as it is
            // only used while the thread runs, which the caller makes sure of.
            let port = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
            Some(Self { port })
        }
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// The CPU time that the thread has used so far, and whether it is waiting for something, as opposed to
    /// for its turn. Nothing if that cannot be read, as once the thread has ended.
    pub fn sample(&self) -> Option<Sample> {
        #[cfg(target_os = "macos")]
        {
            let mut info = std::mem::MaybeUninit::<libc::thread_basic_info>::zeroed();
            let mut count = libc::THREAD_BASIC_INFO_COUNT;
            // SAFETY: The buffer and the count match, as THREAD_BASIC_INFO_COUNT is its size.
            let result = unsafe {
                libc::thread_info(
                    self.port,
                    libc::THREAD_BASIC_INFO as libc::thread_flavor_t,
                    info.as_mut_ptr().cast(),
                    &mut count,
                )
            };
            if result != libc::KERN_SUCCESS {
                return None;
            }
            // SAFETY: Filled in by thread_info.
            let info = unsafe { info.assume_init() };
            let time = |t: libc::time_value_t| {
                Duration::from_secs(t.seconds as u64) + Duration::from_micros(t.microseconds as u64)
            };
            Some(Sample {
                computed: time(info.user_time) + time(info.system_time),
                waiting: matches!(
                    info.run_state,
                    libc::TH_STATE_WAITING | libc::TH_STATE_UNINTERRUPTIBLE
                ),
            })
        }
        #[cfg(not(target_os = "macos"))]
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };

    use super::*;

    /// Samples until the thread is in the state wanted, as it takes a moment to get there.
    fn sample_until(clock: &ThreadClock, waiting: bool) -> Sample {
        let start = Instant::now();
        loop {
            let sample = clock.sample().unwrap();
            if sample.waiting == waiting || start.elapsed() > Duration::from_secs(10) {
                return sample;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn waiting_is_not_computing() {
        let (sender, receiver) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                sender.send(ThreadClock::current().unwrap()).unwrap();
                // Waits for as long as the test wants: no timing to get wrong on a busy machine.
                wait.recv().unwrap();
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    n = std::hint::black_box(n.wrapping_add(1));
                }
            }
        });
        let clock = receiver.recv().unwrap();
        let waiting = sample_until(&clock, true);
        assert!(waiting.waiting, "{waiting:?}");
        std::thread::sleep(Duration::from_millis(200));
        let still = clock.sample().unwrap();
        assert!(still.waiting, "{still:?}");
        // Waiting took no CPU time.
        assert!(
            still.computed - waiting.computed < Duration::from_millis(20),
            "{waiting:?} {still:?}"
        );

        go.send(()).unwrap();
        let start = Instant::now();
        let computing = sample_until(&clock, false);
        assert!(!computing.waiting, "{computing:?}");
        std::thread::sleep(Duration::from_millis(300));
        let computed = clock.sample().unwrap().computed - still.computed;
        let elapsed = start.elapsed();
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        // Less if the machine is busy, but never more than the time that passed.
        assert!(computed > Duration::ZERO, "{computed:?}");
        assert!(
            computed <= elapsed + Duration::from_millis(20),
            "{computed:?} {elapsed:?}"
        );
    }
}
