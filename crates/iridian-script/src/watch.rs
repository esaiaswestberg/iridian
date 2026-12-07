//! Notices functions that hang, and stops them.
//!
//! See docs/adr/0016-per-frame-functions.md.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

use deno_core::v8::IsolateHandle;
use iridian_core::Location;

/// The numbers of callbacks start here. Those below are targets.
const FIRST_CALLBACK: u32 = 1 << 29;

/// A function of the project.
#[derive(Clone, Debug)]
pub struct FunctionInfo {
    pub kind: FunctionKind,
    pub location: Option<Location>,
}

#[derive(Clone, Debug)]
pub enum FunctionKind {
    /// Sets something in every frame, such as "the dimmer of 'front'".
    Sets(String),
    /// Is called when something happens, such as "an onChange handler".
    Callback(String),
}

impl FunctionInfo {
    /// What to say if it is stopped.
    pub fn stopped(&self, limit: Duration) -> String {
        let ms = limit.as_millis();
        match &self.kind {
            FunctionKind::Sets(what) => format!(
                "The function that sets {what} took more than {ms} ms, so it was stopped. It keeps its value until the code changes"
            ),
            FunctionKind::Callback(what) => format!(
                "This took more than {ms} ms, so it was stopped: {what}. It is not called again until the code changes"
            ),
        }
    }

    /// For the middle of a sentence.
    pub fn name(&self) -> String {
        match &self.kind {
            FunctionKind::Sets(what) => format!("the function that sets {what}"),
            FunctionKind::Callback(what) => what.clone(),
        }
    }

    /// What to say if it throws something.
    pub fn failed(&self, message: &str) -> String {
        match &self.kind {
            FunctionKind::Sets(what) => format!(
                "{message}. This is in the function that sets {what}, which keeps its value"
            ),
            FunctionKind::Callback(what) => format!("{message}. This is in {what}"),
        }
    }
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
    /// By target or callback.
    functions: Mutex<HashMap<u32, FunctionInfo>>,
    /// The number of the next callback.
    next_callback: AtomicU32,
    /// How long everything in this frame has taken so far, in nanoseconds, by target or callback.
    spent: Mutex<HashMap<i64, u64>>,
}

/// What a frame has cost.
#[derive(Clone, Debug)]
pub struct Cost {
    pub total: Duration,
    /// What took the longest, if it was a function. Functions at the same place count as one.
    pub most: Option<(FunctionInfo, Duration)>,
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
            next_callback: AtomicU32::new(FIRST_CALLBACK),
            spent: Mutex::default(),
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
        let started = self.started.swap(0, SeqCst);
        if started != 0 {
            let time = self.now().saturating_sub(started);
            let current = self.current.load(SeqCst);
            *self.spent.lock().unwrap().entry(current).or_default() += time;
        }
    }

    /// What has run since this was last called. The details are only worked out if it took longer
    /// than it should.
    pub fn take_cost(&self, budget: Duration) -> Cost {
        let spent = std::mem::take(&mut *self.spent.lock().unwrap());
        let total = Duration::from_nanos(spent.values().sum());
        if total <= budget {
            return Cost { total, most: None };
        }
        let mut by_place: HashMap<_, (Option<FunctionInfo>, u64)> = HashMap::new();
        for (number, time) in spent {
            let function = self.function(number);
            let place = function.as_ref().map(|f| f.location.clone());
            by_place.entry(place).or_insert((function, 0)).1 += time;
        }
        let most = by_place.into_values().max_by_key(|(_, time)| *time);
        let most = most.and_then(|(f, time)| Some((f?, Duration::from_nanos(time))));
        Cost { total, most }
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

    /// Returns a number that stands for it.
    pub fn add_callback(&self, info: FunctionInfo) -> u32 {
        let number = self.next_callback.fetch_add(1, SeqCst);
        self.add_function(number, info);
        number
    }

    pub fn forget(&self, number: u32) {
        self.functions.lock().unwrap().remove(&number);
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
