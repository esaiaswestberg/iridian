//! Runs a project's code.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    task::Poll,
    time::{Duration, Instant},
};

use arc_swap::ArcSwap;
use deno_core::{
    JsRuntime, ModuleSpecifier, RuntimeOptions,
    error::{CoreError, JsError},
    v8::{self, IsolateHandle},
};
use iridian_core::{
    control::ControlValue,
    playback::Moment,
    show::{Command, Declarations, Setting, Target},
};
use iridian_fixtures::AttributeValue;
use tokio::sync::Notify;

use crate::{
    Code, Inbox, LogEntry, LogLevel, ScriptError, TranspileCache, builtin,
    cpu_time::ThreadClock,
    loader::Loader,
    memory,
    ops::{self, HeardAudio, KeptValues, KnownMidi, KnownOsc, SentValues},
    watch::{Cost, Ended, Watch},
};

/// How long loading may take. Anything that takes longer is stuck.
pub const LOAD_LIMIT: Duration = Duration::from_secs(5);
/// How long a function that sets something in every frame may take. Anything that takes longer is
/// stuck.
pub const FRAME_LIMIT: Duration = Duration::from_millis(250);
/// How long everything in a frame should take. Anything that takes longer is worth a warning.
pub const FRAME_BUDGET: Duration = Duration::from_millis(5);
/// There is a warning if this many of the last frames were over budget.
const OVER_BUDGET: (u32, u32) = (3, 64);
/// How often there is such a warning.
const BUDGET_INTERVAL: Duration = Duration::from_secs(10);
/// How often the app's memory is looked at.
const MEMORY_INTERVAL: Duration = Duration::from_millis(250);
/// How long a function may take to stop, once it has been told to.
/// How many times the load limit loading may take while the machine is busy.
const LOAD_BACKSTOP: u32 = 12;
const STOP_LIMIT: Duration = Duration::from_secs(2);
/// How often errors that are not from any one function are reported.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);
const HEAP_LIMIT: usize = 256 << 20;
/// Unrolling makes V8 leave out the checks that let some loops be interrupted, such as
/// `for (;;) new Array(1000)`. Nothing could stop them then, until they use up all memory.
const V8_FLAGS: &str = "--no-turboshaft-loop-unrolling";
/// The code parser is recursive, and running out of stack would end the whole app.
const STACK_SIZE: usize = 64 << 20;

pub struct ScriptOptions {
    /// The project's folder.
    pub project: PathBuf,
    /// The module to run, relative to the project.
    pub entry: String,
    pub cache: TranspileCache,
    /// What to load instead of the project's files.
    pub code: Option<Arc<Code>>,
    /// Normally [`LOAD_LIMIT`].
    pub load_limit: Duration,
    /// Normally [`FRAME_LIMIT`].
    pub frame_limit: Duration,
    /// Normally [`FRAME_BUDGET`].
    pub frame_budget: Duration,
    /// The time for functions that are called while loading.
    pub now: Arc<dyn Fn() -> Moment + Send + Sync>,
    /// The value that a control starts with, if not its default.
    pub kept: Arc<KeptValues>,
    /// What is known of MIDI devices.
    pub midi: Arc<KnownMidi>,
    /// What is known of OSC.
    pub osc: Arc<KnownOsc>,
    /// What there is to hear. Asking is what has Iridian listen.
    pub audio: Arc<HeardAudio>,
    /// Receives what is written with `console`.
    pub log: Arc<dyn Fn(LogEntry) + Send + Sync>,
}

/// What came of loading a script.
#[derive(Debug)]
pub struct Loaded {
    pub declarations: Declarations,
    /// Everything that the script has referred to. Updates refer to these by their position.
    pub targets: Vec<Target>,
    pub duration: Duration,
    /// The values of controls, by their position.
    pub controls: Vec<Option<ControlValue>>,
    /// What was loaded.
    pub code: Arc<Code>,
}

/// What a script has changed since it was loaded.
#[derive(Debug)]
pub struct FrameUpdate {
    /// What it has referred to for the first time. These come after those that are known already.
    pub new_targets: Vec<Target>,
    /// All values that have ever changed since, by the target's position.
    pub values: Vec<(usize, Setting)>,
    pub commands: Vec<Command>,
    /// The controls that it has changed, or that were moved, by their position.
    pub controls: Vec<(usize, ControlValue)>,
    /// The last input to a control that it knew of.
    pub last_input: u64,
    /// The last message from a device or another app that the script knows of.
    pub last_message: u64,
    /// How long it took to compute.
    pub duration: Duration,
}

type OnFrame = Box<dyn FnMut(FrameUpdate) + Send>;
type OnStopped = Box<dyn FnOnce(ScriptError) + Send>;
type OnLoaded = Box<dyn FnOnce(Result<Loaded, ScriptError>) + Send>;

struct Shared {
    /// Taken by whoever is first to tell how loading went.
    on_loaded: Mutex<Option<OnLoaded>>,
    isolate: Mutex<Option<IsolateHandle>>,
    stopped: AtomicBool,
    out_of_memory: AtomicBool,
    stop: Notify,
    tick: Notify,
    /// The time of the latest tick.
    now: ArcSwap<Moment>,
    on_frame: Mutex<Option<OnFrame>>,
    /// Taken by whoever is first to tell that the script has stopped by itself.
    on_stopped: Mutex<Option<OnStopped>>,
    watch: Arc<Watch>,
    inbox: Inbox,
    sent: Arc<SentValues>,
    /// The script thread's, once it has started.
    clock: Mutex<Option<ThreadClock>>,
}

/// Makes a script compute its values for a frame.
#[derive(Clone)]
pub struct Ticker(Arc<Shared>);

impl Ticker {
    /// Never waits. If the script is still busy with an earlier frame, that is followed by the latest
    /// one.
    pub fn tick(&self, now: Moment) {
        self.0.now.store(Arc::new(now));
        self.0.tick.notify_one();
    }
}

impl Shared {
    fn report(&self, result: Result<Loaded, ScriptError>) {
        let on_loaded = self.on_loaded.lock().unwrap().take();
        if let Some(on_loaded) = on_loaded {
            on_loaded(result);
        }
    }

    /// Tells that the script will not do anything more by itself.
    fn report_stopped(&self, error: ScriptError) {
        let on_stopped = self.on_stopped.lock().unwrap().take();
        if let Some(on_stopped) = on_stopped {
            on_stopped(error);
        }
    }

    fn terminate(&self) {
        self.stopped.store(true, SeqCst);
        self.stop.notify_one();
        if let Some(isolate) = &*self.isolate.lock().unwrap() {
            isolate.terminate_execution();
        }
    }
}

/// A script on a thread of its own. Stops when dropped.
pub struct Script {
    shared: Arc<Shared>,
}

impl Script {
    /// Starts loading a script. `on_loaded` is called once, from another thread, unless the script
    /// is dropped first.
    ///
    /// Every load gets a new isolate on a new thread, because isolates that share a thread must be
    /// dropped in the reverse order of their creation.
    pub fn start(
        options: ScriptOptions,
        on_loaded: impl FnOnce(Result<Loaded, ScriptError>) + Send + 'static,
    ) -> io::Result<Self> {
        static PLATFORM: Once = Once::new();
        PLATFORM.call_once(|| {
            v8::V8::set_flags_from_string(V8_FLAGS);
            JsRuntime::init_platform(None)
        });

        let shared = Arc::new(Shared {
            on_loaded: Mutex::new(Some(Box::new(on_loaded))),
            isolate: Mutex::default(),
            stopped: AtomicBool::new(false),
            out_of_memory: AtomicBool::new(false),
            stop: Notify::new(),
            tick: Notify::new(),
            now: ArcSwap::default(),
            on_frame: Mutex::default(),
            on_stopped: Mutex::default(),
            watch: Arc::new(Watch::new()),
            inbox: Inbox::default(),
            sent: Arc::default(),
            clock: Mutex::default(),
        });
        let script = Self {
            shared: shared.clone(),
        };

        let (limit, frame_limit) = (options.load_limit, options.frame_limit);
        let log = options.log.clone();
        let thread = std::thread::Builder::new()
            .name("script".into())
            .stack_size(STACK_SIZE)
            .spawn({
                let shared = shared.clone();
                move || {
                    *shared.clock.lock().unwrap() = ThreadClock::current();
                    let result = catch_unwind(AssertUnwindSafe(|| run(&shared, options)));
                    shared.isolate.lock().unwrap().take();
                    if result.is_err() {
                        let error = ScriptError::new("The script engine crashed", None);
                        shared.report(Err(error.clone()));
                        shared.report_stopped(error);
                    }
                }
            })?;

        std::thread::Builder::new()
            .name("script watchdog".into())
            .spawn(move || {
                let started = Instant::now();
                // Loading is limited by how long the script computes or waits for something, as an
                // endless loop or a lock that is never let go of does. While the machine is busy, it
                // waits for its turn, which takes longer but is not the script's doing. The backstop is
                // for where that cannot be told.
                let backstop = (limit * LOAD_BACKSTOP).max(Duration::from_secs(60));
                let mut spent = Spent::new(started);
                let mut memory = MemoryGuard::new();
                let waiting = || shared.on_loaded.lock().unwrap().is_some();
                while waiting() && !shared.stopped.load(SeqCst) && !thread.is_finished() {
                    if memory.is_over() {
                        shared.report(Err(ScriptError::new(MEMORY_PROBLEM, None)));
                        shared.terminate();
                        return;
                    }
                    let clock = *shared.clock.lock().unwrap();
                    let used = spent.update(clock);
                    if used >= limit || started.elapsed() >= backstop {
                        // Reported before the script has stopped, which can take a while.
                        let over = if used >= limit { limit } else { backstop };
                        let seconds = over.as_secs_f64();
                        shared.report(Err(ScriptError::new(
                            format!(
                                "Loading took more than {seconds} s. Is there an endless loop?"
                            ),
                            None,
                        )));
                        shared.terminate();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let running = || !shared.stopped.load(SeqCst) && !thread.is_finished();
                watch_frames(&shared, frame_limit, running, &mut memory, &*log);
            })?;
        Ok(script)
    }

    /// For what happens outside.
    pub fn inbox(&self) -> Inbox {
        self.shared.inbox.clone()
    }

    /// Lets a script know what is sent. `find` returns what a target was last sent with, by its number.
    /// It is called from the script's thread.
    pub fn set_sent(&self, find: impl Fn(usize) -> Option<AttributeValue> + Send + 'static) {
        *self.shared.sent.lock().unwrap() = Some(Box::new(find));
    }

    /// Lets a script that has loaded set values in every frame. `on_frame` is called after each tick
    /// that the script has kept up with, and `on_stopped` if it stops by itself. Both are called from
    /// other threads, so neither should wait.
    pub fn run(
        &self,
        on_frame: impl FnMut(FrameUpdate) + Send + 'static,
        on_stopped: impl FnOnce(ScriptError) + Send + 'static,
    ) -> Ticker {
        *self.shared.on_frame.lock().unwrap() = Some(Box::new(on_frame));
        *self.shared.on_stopped.lock().unwrap() = Some(Box::new(on_stopped));
        Ticker(self.shared.clone())
    }
}

/// How long a thread has computed or waited for something, as opposed to for its turn.
struct Spent {
    blocked: Duration,
    computed: Duration,
    checked: Instant,
}

impl Spent {
    fn new(now: Instant) -> Self {
        Self {
            blocked: Duration::ZERO,
            computed: Duration::ZERO,
            checked: now,
        }
    }

    /// Where the thread cannot be watched, or once it has ended, all of the time since it started.
    fn update(&mut self, clock: Option<ThreadClock>) -> Duration {
        let now = Instant::now();
        let since = now - self.checked;
        self.checked = now;
        match clock.and_then(|clock| clock.sample()) {
            Some(sample) => {
                self.computed = sample.computed;
                if sample.waiting {
                    self.blocked += since;
                }
            }
            // It has not started yet.
            None if clock.is_none() && cfg!(target_os = "macos") => {}
            None => self.blocked += since,
        }
        self.blocked + self.computed
    }
}

const HOLDS: &str = "Everything that functions set keeps its value until the code changes";
const MEMORY_PROBLEM: &str = "The script used far too much memory";

/// Notices when the app uses a lot more memory than before. Whatever it is that does so, this is
/// the best there is to do about it.
struct MemoryGuard {
    before: Option<u64>,
    checked: Instant,
}

impl MemoryGuard {
    fn new() -> Self {
        Self {
            before: memory::app_memory(),
            checked: Instant::now(),
        }
    }

    fn is_over(&mut self) -> bool {
        if self.checked.elapsed() < MEMORY_INTERVAL {
            return false;
        }
        self.checked = Instant::now();
        let (Some(before), Some(now)) = (self.before, memory::app_memory()) else {
            return false;
        };
        // It may have shrunk since, such as when an earlier script ended.
        self.before = Some(before.min(now));
        now.saturating_sub(before) > memory::GROWTH_LIMIT
    }
}

/// Warns about frames that take too long to compute.
struct Budget {
    limit: Duration,
    /// Whether each of the last frames was over it, as bits.
    recent: u64,
    warned: Option<Instant>,
}

impl Budget {
    fn check(&mut self, cost: Cost) -> Option<LogEntry> {
        self.recent = self.recent << 1 | u64::from(cost.total > self.limit);
        let (most, among) = OVER_BUDGET;
        let over = (self.recent << (64 - among)).count_ones();
        let quiet = self.warned.is_some_and(|at| at.elapsed() < BUDGET_INTERVAL);
        if over < most || quiet || cost.total <= self.limit {
            return None;
        }
        self.warned = Some(Instant::now());
        let ms = |time: Duration| format!("{:.1} ms", time.as_secs_f64() * 1e3);
        let mut message = format!(
            "The code takes {} per frame, which is more than {}",
            ms(cost.total),
            ms(self.limit)
        );
        let mut location = None;
        if let Some((function, time)) = cost.most {
            message += &format!(". {} of that is for {}", ms(time), function.name());
            location = function.location;
        }
        Some(LogEntry {
            level: LogLevel::Warn,
            message,
            location,
        })
    }
}

/// Stops functions that take too long, until the script ends.
fn watch_frames(
    shared: &Shared,
    limit: Duration,
    running: impl Fn() -> bool,
    memory: &mut MemoryGuard,
    log: &(dyn Fn(LogEntry) + Send + Sync),
) {
    while running() {
        std::thread::sleep((limit / 10).min(Duration::from_millis(25)));
        let isolate = shared.isolate.lock().unwrap().clone();
        let Some(isolate) = isolate else { return };
        if memory.is_over() {
            let message = format!("{MEMORY_PROBLEM}. {HOLDS}");
            shared.report_stopped(ScriptError::new(message, None));
            return shared.terminate();
        }
        // Told from here, because it may never stop.
        if let Some(target) = shared.watch.check(limit, &isolate)
            && let Some(function) = shared.watch.function(target)
        {
            log(LogEntry {
                level: LogLevel::Error,
                message: function.stopped(limit),
                location: function.location,
            });
        }
        if shared.watch.running_for(limit + STOP_LIMIT).is_some() {
            return shared.report_stopped(ScriptError::new(
                format!("A function cannot be stopped. {HOLDS}"),
                None,
            ));
        }
    }
}

impl Drop for Script {
    /// Does not wait, as a script can take seconds to stop if it is inside a long native call.
    fn drop(&mut self) {
        self.shared.on_loaded.lock().unwrap().take();
        self.shared.on_frame.lock().unwrap().take();
        self.shared.on_stopped.lock().unwrap().take();
        self.shared.terminate();
    }
}

/// Runs a script from loading until it is stopped.
fn run(shared: &Arc<Shared>, options: ScriptOptions) {
    let tokio = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(tokio) => tokio,
        Err(e) => {
            let message = format!("Could not start the script: {e}");
            return shared.report(Err(ScriptError::new(message, None)));
        }
    };
    // All of it, because deno_core aborts the process if V8 posts a delayed task for an isolate that
    // was created outside a tokio runtime.
    tokio.block_on(async {
        let started = Instant::now();
        let project = match options.project.canonicalize() {
            Ok(project) => project,
            Err(e) => {
                let message = format!("{}: {e}", options.project.display());
                return shared.report(Err(ScriptError::new(message, None)));
            }
        };
        let replay = options.code.is_some();
        let loader = Loader::new(&project, options.cache, options.code);
        let mut runtime = create(shared, &project, loader.clone(), options.log.clone(), options.kept, options.midi, options.osc, options.audio, (options.now)());
        let result = tokio::select! {
            result = load(shared, &mut runtime, &project, &options.entry, replay, &loader, &*options.now) => result,
            // After being terminated, V8 may never say so.
            () = shared.stop.notified() => Err(ScriptError::new("The script was stopped", None)),
        };
        if shared.out_of_memory.load(SeqCst) {
            let limit = HEAP_LIMIT >> 20;
            let message = format!("The script used more than {limit} MB of memory");
            return shared.report(Err(ScriptError::new(message, None)));
        }
        let failed = result.is_err();
        let state = runtime.op_state();
        // Nothing counts until the first tick.
        shared.watch.idle();
        shared.watch.take_cost(Duration::MAX);
        let targets = ops::targets(&state.borrow());
        let known = targets.len();
        let controls = ops::take_controls(&mut state.borrow_mut());
        let declarations = ops::take_declarations(&mut state.borrow_mut());
        shared.report(result.map(|()| Loaded {
            declarations,
            targets,
            controls,
            duration: started.elapsed(),
            code: Arc::new(loader.code()),
        }));
        if !failed {
            let budget = options.frame_budget;
            run_frames(shared, &mut runtime, &project, known, budget, &*options.log).await;
        }
    });
}

/// Calls the script's functions on every tick, until it is stopped.
async fn run_frames(
    shared: &Shared,
    runtime: &mut JsRuntime,
    project: &Path,
    mut known: usize,
    budget: Duration,
    log: &(dyn Fn(LogEntry) + Send + Sync),
) {
    let state = runtime.op_state();
    let isolate = runtime.v8_isolate().thread_safe_handle();
    let on_frame = ops::on_frame(&state.borrow());
    let Some(on_frame) = on_frame else { return };
    let mut reported: Option<Instant> = None;
    let mut error = |error: ScriptError| {
        // The same may happen in every frame.
        if reported.is_some_and(|at| at.elapsed() < REPORT_INTERVAL) {
            return;
        }
        reported = Some(Instant::now());
        log(LogEntry {
            level: LogLevel::Error,
            message: error.message,
            location: error.location,
        });
    };
    let mut stopped_target = -1;
    let mut first = true;
    let mut budget = Budget {
        limit: budget,
        recent: 0,
        warned: None,
    };
    loop {
        tokio::select! {
            biased;
            () = shared.stop.notified() => {}
            () = shared.tick.notified() => {}
        }
        if shared.stopped.load(SeqCst) {
            return;
        }
        let now = shared.now.load_full();
        let time = now.time;
        ops::set_now(&mut state.borrow_mut(), &now);
        shared.watch.begin(-1);
        let called = call(runtime, &on_frame, time, stopped_target, false).await;
        shared.watch.begin(-1);
        // Promises and the like. What the project's code does there is not for any one function.
        let polled = match &called {
            Ok(()) => pump(runtime).await,
            Err(_) => Ok(()),
        };
        stopped_target = -1;
        let ended = shared.watch.end(&isolate);
        if shared.out_of_memory.load(SeqCst) {
            let limit = HEAP_LIMIT >> 20;
            return shared.report_stopped(ScriptError::new(
                format!("The script used more than {limit} MB of memory. {HOLDS}"),
                None,
            ));
        }
        if shared.stopped.load(SeqCst) {
            return;
        }
        match ended {
            Ended::InTime => {
                if let Err(e) = called {
                    error(ScriptError::from_js(project, &e));
                }
                if let Err(e) = polled {
                    error(ScriptError::from_core(project, &e));
                }
            }
            // The function will not be called again.
            Ended::Stopped(target) if target >= 0 => stopped_target = target,
            Ended::Stopped(_) => {
                return shared.report_stopped(ScriptError::new(
                    format!("Code that runs after a promise took too long. {HOLDS}"),
                    None,
                ));
            }
        }
        let cost = shared.watch.take_cost(budget.limit);
        let duration = cost.total;
        // V8 has not optimised anything in the first one. It has been told already if one was stopped.
        if !first
            && stopped_target < 0
            && let Some(warning) = budget.check(cost)
        {
            log(warning);
        }
        first = false;
        let update = ops::take_update(&mut state.borrow_mut(), &mut known, duration);
        // Not held while calling, as the owner takes it out when it is dropped.
        let callback = shared.on_frame.lock().unwrap().take();
        if let Some(mut callback) = callback {
            callback(update);
            let mut on_frame = shared.on_frame.lock().unwrap();
            if !shared.stopped.load(SeqCst) {
                *on_frame = Some(callback);
            }
        }
    }
}

/// Calls the SDK's function for a frame. `stopped` is the target of a function that was stopped in
/// the last one, or negative.
async fn call(
    runtime: &mut JsRuntime,
    on_frame: &v8::Global<v8::Function>,
    time: Duration,
    stopped: i64,
    loading: bool,
) -> Result<(), Box<JsError>> {
    let result = {
        deno_core::scope!(scope, runtime);
        let time: v8::Local<v8::Value> = v8::Number::new(scope, time.as_secs_f64()).into();
        let stopped: v8::Local<v8::Value> = v8::Number::new(scope, stopped as f64).into();
        let loading: v8::Local<v8::Value> = v8::Boolean::new(scope, loading).into();
        let args = [time, stopped, loading].map(|arg| v8::Global::new(scope, arg));
        JsRuntime::scoped_call_with_args(scope, on_frame, &args)
    };
    result.await.map(drop)
}

/// Runs what is waiting to run, such as what follows a promise, without waiting for more.
async fn pump(runtime: &mut JsRuntime) -> Result<(), CoreError> {
    std::future::poll_fn(|cx| match runtime.poll_event_loop(cx, Default::default()) {
        Poll::Ready(result) => Poll::Ready(result),
        Poll::Pending => Poll::Ready(Ok(())),
    })
    .await
}

#[allow(clippy::too_many_arguments)]
fn create(
    shared: &Arc<Shared>,
    project: &Path,
    loader: Rc<Loader>,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
    kept: Arc<KeptValues>,
    midi: Arc<KnownMidi>,
    osc: Arc<KnownOsc>,
    audio: Arc<HeardAudio>,
    now: Moment,
) -> JsRuntime {
    let mut runtime = JsRuntime::new(RuntimeOptions {
        module_loader: Some(loader),
        extensions: vec![ops::iridian::init()],
        create_params: Some(
            v8::CreateParams::default()
                .heap_limits(0, HEAP_LIMIT)
                .array_buffer_allocator(memory::limited_allocator(memory::BUFFER_LIMIT)),
        ),
        ..Default::default()
    });
    ops::set_up(
        &mut runtime.op_state().borrow_mut(),
        project,
        log,
        shared.watch.clone(),
        kept,
        midi,
        osc,
        audio,
        shared.inbox.clone(),
        shared.sent.clone(),
        now,
    );
    let isolate = runtime.v8_isolate().thread_safe_handle();
    *shared.isolate.lock().unwrap() = Some(isolate.clone());
    if shared.stopped.load(SeqCst) {
        isolate.terminate_execution();
    }
    let shared = shared.clone();
    runtime.add_near_heap_limit_callback(move |current, _| {
        shared.out_of_memory.store(true, SeqCst);
        shared.stop.notify_one();
        isolate.terminate_execution();
        // Room for unwinding. V8 ends the process if it hits a limit that is not raised.
        current * 2
    });
    runtime
}

async fn load(
    shared: &Shared,
    runtime: &mut JsRuntime,
    project: &Path,
    entry: &str,
    replay: bool,
    loader: &Loader,
    now: &(dyn Fn() -> Moment + Send + Sync),
) -> Result<(), ScriptError> {
    let entry_path = project.join(entry);
    if !replay && !entry_path.is_file() {
        let message = format!("Cannot find {entry}, which iridian.json names as the entry");
        return Err(ScriptError::new(message, None));
    }
    let sdk = ModuleSpecifier::parse(builtin::SDK).expect("a valid URL");
    let entry = ModuleSpecifier::from_file_path(&entry_path)
        .map_err(|()| ScriptError::new(format!("Not a path: {entry}"), None))?;

    let js = |error: Box<JsError>| ScriptError::from_js(project, &error);
    runtime
        .execute_script("iridian:bootstrap", include_str!("bootstrap.js"))
        .map_err(js)?;
    evaluate(runtime, project, &sdk, loader).await?;
    runtime
        .execute_script("iridian:lockdown", include_str!("lockdown.js"))
        .map_err(js)?;
    evaluate(runtime, project, &entry, loader).await?;
    // Functions are called now, so that the show has their values from its very first frame. If one
    // fails, so does loading, and what was running before carries on.
    let on_frame = ops::on_frame(&runtime.op_state().borrow());
    if let Some(on_frame) = on_frame {
        let now = now();
        ops::set_now(&mut runtime.op_state().borrow_mut(), &now);
        let called = call(runtime, &on_frame, now.time, -1, true).await;
        called.map_err(|e| {
            let error = js(e);
            // Such as if it returned something wrong, as then it is not where that is noticed.
            let function = shared.watch.current();
            match (&error.location, function) {
                (None, Some(function)) => ScriptError::new(error.message, function.location),
                _ => error,
            }
        })?;
    }
    Ok(())
}

async fn evaluate(
    runtime: &mut JsRuntime,
    project: &Path,
    module: &ModuleSpecifier,
    loader: &Loader,
) -> Result<(), ScriptError> {
    let result = async {
        let id = if module.scheme() == builtin::SCHEME {
            runtime.load_side_es_module(module).await?
        } else {
            runtime.load_main_es_module(module).await?
        };
        let evaluated = runtime.mod_evaluate(id);
        runtime.run_event_loop(Default::default()).await?;
        evaluated.await
    }
    .await;
    result.map_err(|error| {
        let error = ScriptError::from_core(project, &error);
        match loader.take_problem() {
            // It knows where the import is, while V8 only knows of the failure.
            Some(problem) if error.message.contains(&problem.message) => problem,
            _ => error,
        }
    })
}
