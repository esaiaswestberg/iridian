//! Real-time scheduling for the engine thread.

use std::{io, time::Duration};

/// Asks the system to run the current thread on time, every `period`.
///
/// On macOS this is the time-constraint policy that audio software uses. The thread may be demoted
/// if it computes for long without sleeping, so it must not be used for unbounded work.
#[cfg(target_os = "macos")]
pub fn make_current_thread_realtime(period: Duration) -> io::Result<()> {
    use mach2::{kern_return::KERN_SUCCESS, mach_time, thread_policy::*, traps::mach_task_self};

    // SAFETY: plain system calls on the current thread, with pointers to locals of the right size.
    unsafe {
        let mut timebase = mach_time::mach_timebase_info_data_t { numer: 0, denom: 0 };
        mach_time::mach_timebase_info(&mut timebase);
        let ticks = |time: Duration| {
            let ticks =
                time.as_nanos() * u128::from(timebase.denom) / u128::from(timebase.numer.max(1));
            u32::try_from(ticks).unwrap_or(u32::MAX)
        };
        let constraint = (period / 2).min(Duration::from_millis(5));
        let mut policy = thread_time_constraint_policy {
            period: ticks(period),
            computation: ticks((period / 10).min(Duration::from_millis(1))),
            constraint: ticks(constraint),
            preemptible: 1,
        };
        let thread = mach2::mach_init::mach_thread_self();
        let result = thread_policy_set(
            thread,
            THREAD_TIME_CONSTRAINT_POLICY,
            (&raw mut policy).cast(),
            THREAD_TIME_CONSTRAINT_POLICY_COUNT,
        );
        mach2::mach_port::mach_port_deallocate(mach_task_self(), thread);
        if result != KERN_SUCCESS {
            return Err(io::Error::other(format!(
                "thread_policy_set failed with code {result}"
            )));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn make_current_thread_realtime(_period: Duration) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_system_accepts_the_policy() {
        for hz in [1, 44, 200] {
            make_current_thread_realtime(Duration::from_secs(1) / hz).unwrap();
        }
    }
}
