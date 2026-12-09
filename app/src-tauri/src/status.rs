//! How the engine and the script are doing.

use std::time::{Duration, Instant};

use iridian_show::{ScriptState, ScriptStatus, Session};
use serde::Serialize;

/// Over how long the frame rate is measured.
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq, Serialize)]
pub struct EngineView {
    /// Frames per second, rounded. Nothing until it has been measured.
    fps: Option<u32>,
    /// Frames that were late or never ran, since the project was opened.
    late: u64,
    /// How long the engine takes for a frame, and has for one, in tenths of a millisecond, since the
    /// project was opened.
    work: Work,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct Work {
    average: u64,
    p99: u64,
    worst: u64,
    period: u64,
}

fn tenths(time: Duration) -> u64 {
    (time.as_secs_f64() * 1e4).round() as u64
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptView {
    /// `loading`, `running`, `failed` or `stopped`.
    state: &'static str,
    /// How long the last successful load took, in milliseconds.
    load_time: Option<u64>,
    /// How long the code takes to compute a frame, in tenths of a millisecond.
    frame_time: u64,
    /// How many type errors the code has.
    type_errors: usize,
}

impl From<ScriptStatus> for ScriptView {
    fn from(status: ScriptStatus) -> Self {
        Self {
            state: match status.state {
                ScriptState::Loading => "loading",
                ScriptState::Running => "running",
                ScriptState::Failed => "failed",
                ScriptState::Stopped => "stopped",
            },
            load_time: status.load_time.map(|time| time.as_millis() as u64),
            frame_time: (status.frame_time.as_secs_f64() * 1e4).round() as u64,
            type_errors: status.type_errors,
        }
    }
}

/// Measures the engine's frame rate.
#[derive(Default)]
pub struct Meter {
    /// When the measurement started, and the number of frames at that time.
    start: Option<(Instant, u64)>,
    fps: Option<u32>,
}

impl Meter {
    pub fn read(&mut self, session: &Session) -> EngineView {
        let stats = session.engine_stats();
        EngineView {
            fps: self.measure(Instant::now(), stats.frames),
            late: stats.late + stats.skipped,
            work: Work {
                average: tenths(stats.average_work),
                p99: tenths(stats.p99_work),
                worst: tenths(stats.worst_work),
                period: tenths(session.frame_period()),
            },
        }
    }

    /// Starts over, for another project.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn measure(&mut self, now: Instant, frames: u64) -> Option<u32> {
        let (start, before) = *self.start.get_or_insert((now, frames));
        let elapsed = now.duration_since(start);
        // There are fewer if it is another engine.
        let counted = frames.checked_sub(before);
        if elapsed >= INTERVAL || counted.is_none() {
            self.fps = counted.map(|n| (n as f64 / elapsed.as_secs_f64()).round() as u32);
            self.start = Some((now, frames));
        }
        self.fps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_rate_is_measured_each_second() {
        let mut meter = Meter::default();
        let start = Instant::now();
        let mut at = |ms, frames| meter.measure(start + Duration::from_millis(ms), frames);
        assert_eq!(at(0, 100), None);
        assert_eq!(at(500, 122), None);
        assert_eq!(at(1000, 144), Some(44));
        assert_eq!(at(1500, 150), Some(44));
        // It stopped.
        assert_eq!(at(2000, 150), Some(6));
        assert_eq!(at(3000, 150), Some(0));
        // Another project was opened.
        assert_eq!(at(3500, 10), None);
        assert_eq!(at(4500, 40), Some(30));
    }
}
