//! Notices functions that hang, and stops them.
//!
//! See docs/adr/0016-per-frame-functions.md.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicI64, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

use deno_core::v8::IsolateHandle;
use iridian_core::Location;

/// A function that sets something in every frame.
#[derive(Clone, Debug)]
pub struct FunctionInfo {
    /// What it sets, such as "the dimmer of 'front'".
    pub sets: String,
    pub location: Option<Location>,
}

/// What is running, for a thread that watches it.
pub struct Watch {
    epoch: Instant,
    /// When the function that is running was started, in nanoseconds since `epoch`. 0 if none is.
    started: AtomicU64,
    /// The target of the function that is running. Negative if it is something else.
    current: AtomicI64,
    /// The target of what was stopped. Locked to stop something, and to say that all is over.
    stopped: Mutex<Option<i64>>,
    /// By target.
    functions: Mutex<HashMap<u32, FunctionInfo>>,
}

/// How a frame went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    InTime,
    /// Something was stopped: the function with this target, or something else if it is negative.
    Stopped(i64),
}

impl Watch {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
            started: AtomicU64::new(0),
            current: AtomicI64::new(-1),
            stopped: Mutex::default(),
            functions: Mutex::default(),
        }
    }

    fn now(&self) -> u64 {
        (self.epoch.elapsed().as_nanos() as u64).max(1)
    }

    /// The script is about to call the function for a target, or to do something else.
    pub fn begin(&self, target: i64) {
        // Not both at once, so `check` must never see the one's target with the other's start.
        self.idle();
        self.current.store(target, SeqCst);
        self.started.store(self.now(), SeqCst);
    }

    /// Nothing is running that could take too long.
    pub fn idle(&self) {
        self.started.store(0, SeqCst);
    }

    /// The script is done with a frame. If it was stopped, it can carry on with the next.
    pub fn end(&self, isolate: &IsolateHandle) -> Ended {
        let mut stopped = self.stopped.lock().unwrap();
        self.idle();
        let Some(target) = stopped.take() else {
            return Ended::InTime;
        };
        isolate.cancel_terminate_execution();
        Ended::Stopped(target)
    }

    /// Stops what is running if it takes longer than the limit. Returns its target if so, but only
    /// once.
    pub fn check(&self, limit: Duration, isolate: &IsolateHandle) -> Option<i64> {
        self.running_for(limit)?;
        let mut stopped = self.stopped.lock().unwrap();
        let started = self.running_for(limit)?;
        let target = self.current.load(SeqCst);
        // It may just have ended.
        if stopped.is_some() || self.started.load(SeqCst) != started {
            return None;
        }
        *stopped = Some(target);
        isolate.terminate_execution();
        Some(target)
    }

    /// Whether what is running has not been over for a time. Nothing if not.
    pub fn running_for(&self, time: Duration) -> Option<u64> {
        let started = self.started.load(SeqCst);
        let running = (self.epoch.elapsed().as_nanos() as u64).saturating_sub(started);
        (started != 0 && u128::from(running) > time.as_nanos()).then_some(started)
    }

    pub fn add_function(&self, target: u32, info: FunctionInfo) {
        self.functions.lock().unwrap().insert(target, info);
    }

    /// The function that is running, or was the last to.
    pub fn current(&self) -> Option<FunctionInfo> {
        self.function(self.current.load(SeqCst))
    }

    pub fn function(&self, target: i64) -> Option<FunctionInfo> {
        let target = u32::try_from(target).ok()?;
        self.functions.lock().unwrap().get(&target).cloned()
    }
}
