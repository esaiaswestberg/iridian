//! An open project.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use arc_swap::ArcSwapOption;
use iridian_core::{
    ControlKey, Frame, Problem, ShowGraph,
    control::{ControlInput, ControlValue},
    show::Command,
};
use iridian_engine::{Engine, FrameRate, LoopStats, Tick};
use iridian_fixtures::AttributeValues;
use iridian_io_dmx::{Outputs, artnet::Node};
use iridian_project::{Manifest, ManifestError, STATE_FILE, SavedState, Watcher};
use iridian_script::{
    Code, FRAME_BUDGET, FRAME_LIMIT, LOAD_LIMIT, Loaded, LogLevel, Script, ScriptError,
    ScriptOptions, Ticker, TranspileCache,
};

use serde_json::Value;

use crate::{
    ControlChanges, Log, OutputInfo, TypeChecker,
    checks::Checks,
    controls::{Controls, start_value},
    frames::Places,
    outputs::OutputManager,
    saver::Saver,
};

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("{0}: {1}")]
    Folder(PathBuf, io::Error),
    #[error("Could not start the engine: {0}")]
    Engine(io::Error),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptState {
    /// For the first time, or again.
    #[default]
    Loading,
    /// The code on disk is running.
    Running,
    /// The code on disk could not be loaded. If an earlier version could, it is still running.
    Failed,
    /// The code ran, but did something that it cannot carry on from. What it has set stays as it is.
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptStatus {
    pub state: ScriptState,
    /// How long the last successful load took.
    pub load_time: Option<Duration>,
    /// How long the code takes to compute a frame.
    pub frame_time: Duration,
    /// How many type errors the code on disk has.
    pub type_errors: usize,
}

/// How to open a project.
#[derive(Clone, Debug)]
pub struct SessionOptions {
    /// Whether to send anything, until told otherwise.
    pub outputs_enabled: bool,
    /// How long code must have run to be started again if it stops by itself. If it stops sooner, it
    /// would only do so again.
    pub restart_after: Duration,
    /// What checks types. Nothing if they are not to be checked.
    pub type_checker: Option<TypeChecker>,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            outputs_enabled: true,
            restart_after: Duration::from_secs(10),
            type_checker: None,
        }
    }
}

enum Message {
    Reload,
    /// Only the manifest has changed.
    Manifest,
    Loaded {
        /// Which load this is about.
        generation: u64,
        result: Result<Loaded, ScriptError>,
    },
    /// The running code wants something.
    Commands {
        generation: u64,
        commands: Vec<Command>,
    },
    /// The running code has stopped by itself.
    Stopped {
        generation: u64,
        error: ScriptError,
    },
    Stop,
}

struct Shared {
    project: PathBuf,
    name: String,
    engine: Engine,
    outputs: Mutex<OutputManager>,
    log: Arc<Log>,
    script: Mutex<ScriptStatus>,
    frames: Arc<Frames>,
    controls: Arc<Controls>,
    /// Whether the values of controls are kept between launches.
    persist_state: Arc<AtomicBool>,
}

/// How much of the average the last frame makes up.
const SMOOTHING: f64 = 0.1;

/// How the engine tells the running code about frames.
#[derive(Default)]
struct Frames {
    /// When the next frame is due, in nanoseconds.
    next: AtomicU64,
    /// How long the code takes to compute one on average, in nanoseconds.
    cost: AtomicU64,
    /// Nothing until there is code.
    ticker: ArcSwapOption<Ticker>,
}

impl Frames {
    fn add_cost(&self, duration: Duration) {
        let before = self.cost.load(SeqCst) as f64;
        let cost = before + (duration.as_nanos() as f64 - before) * SMOOTHING;
        self.cost.store(cost as u64, SeqCst);
    }

    /// Called by the engine, so this does not wait.
    fn tick(&self, tick: Tick) {
        self.next.store(tick.next.as_nanos() as u64, SeqCst);
        if let Some(ticker) = &*self.ticker.load() {
            ticker.tick(tick.next);
        }
    }
}

/// An open project. Closes when dropped.
pub struct Session {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    thread: Option<JoinHandle<()>>,
    /// Nothing if the system does not let us watch.
    _watcher: Option<Watcher>,
    // Dropped once nothing changes any more.
    _saver: Saver,
    checks: Option<Checks>,
}

impl Session {
    /// Opens a project and starts loading its code, now and whenever it changes. The session opens even if that fails later, so
    /// that the code can be fixed.
    pub fn open(project: &Path, log: Arc<Log>) -> Result<Self, OpenError> {
        Self::open_with(project, log, SessionOptions::default())
    }

    pub fn open_with(
        project: &Path,
        log: Arc<Log>,
        options: SessionOptions,
    ) -> Result<Self, OpenError> {
        let project = project
            .canonicalize()
            .map_err(|e| OpenError::Folder(project.into(), e))?;
        let manifest = Manifest::load(&project)?;
        let outputs = Arc::new(Outputs::new());
        outputs.set_enabled(options.outputs_enabled);
        let mut manager = OutputManager::new(outputs.clone());
        manager.apply(&manifest, &project, &log);
        let frames = Arc::new(Frames::default());
        let publish = {
            let frames = frames.clone();
            move |frame, tick| {
                outputs.publish(frame);
                frames.tick(tick);
            }
        };
        let engine = Engine::start(frame_rate(&manifest), publish).map_err(OpenError::Engine)?;
        let shared = Arc::new(Shared {
            project,
            name: manifest.name,
            engine,
            outputs: Mutex::new(manager),
            log,
            script: Mutex::default(),
            frames,
            controls: Arc::default(),
            persist_state: Arc::new(manifest.persist_state.into()),
        });
        let saved = match manifest.persist_state {
            true => SavedState::load(&shared.project).unwrap_or_else(|error| {
                let message = format!(
                    "The values of controls could not be read from {STATE_FILE}, so they start from their defaults: {error}"
                );
                shared.log.write(LogLevel::Warn, message);
                SavedState::default()
            }),
            false => SavedState::default(),
        };
        shared.controls.restore(&saved);
        let saver = Saver::start(
            &shared.project,
            shared.controls.clone(),
            shared.persist_state.clone(),
            shared.log.clone(),
            saved,
        )
        .map_err(OpenError::Engine)?;
        let checks = options
            .type_checker
            .map(|checker| Checks::start(checker, &shared.project, shared.log.clone()))
            .transpose()
            .map_err(OpenError::Engine)?;
        let (messages, rx) = mpsc::channel();
        let controller = Controller {
            shared: shared.clone(),
            messages: messages.clone(),
            cache: TranspileCache::default(),
            generation: 0,
            restart_after: options.restart_after,
            check_types: match &checks {
                Some(checks) => Box::new(checks.request()),
                None => Box::new(|| {}),
            },
            entry: None,
            outdated: false,
            loading: None,
            running: None,
        };
        let thread = std::thread::Builder::new()
            .name("session".into())
            .spawn(move || controller.run(rx))
            .map_err(OpenError::Engine)?;
        let watcher = Watcher::new(&shared.project, {
            let messages = messages.clone();
            move |changes| {
                let message = match changes.only_manifest() {
                    true => Message::Manifest,
                    false => Message::Reload,
                };
                let _ = messages.send(message);
            }
        });
        let watcher = watcher.map_err(|e| {
            let message = format!("Changes to the project will not be noticed: {e}");
            shared.log.write(LogLevel::Error, message);
        });
        let session = Self {
            shared,
            messages,
            thread: Some(thread),
            _watcher: watcher.ok(),
            _saver: saver,
            checks,
        };
        session.reload();
        Ok(session)
    }

    pub fn project(&self) -> &Path {
        &self.shared.project
    }

    /// The show's name.
    pub fn name(&self) -> &str {
        &self.shared.name
    }

    /// Loads the code again. If that fails, the version that is running carries on.
    pub fn reload(&self) {
        let _ = self.messages.send(Message::Reload);
    }

    /// The type errors of the code on disk.
    pub fn type_errors(&self) -> Vec<Problem> {
        self.checks.as_ref().map(Checks::errors).unwrap_or_default()
    }

    pub fn script(&self) -> ScriptStatus {
        ScriptStatus {
            frame_time: Duration::from_nanos(self.shared.frames.cost.load(SeqCst)),
            type_errors: self.checks.as_ref().map_or(0, Checks::count),
            ..self.shared.script.lock().unwrap().clone()
        }
    }

    /// The show that is running.
    pub fn show(&self) -> Arc<ShowGraph> {
        self.shared.engine.show().graph.clone()
    }

    /// The show that is running, with the values of each part of each fixture as they are now.
    pub fn values(&self) -> (Arc<ShowGraph>, Vec<AttributeValues>) {
        let show = self.shared.engine.show();
        (show.graph.clone(), show.attributes())
    }

    /// Moves a control, or presses a button.
    pub fn operate(&self, control: &ControlKey, input: ControlInput) {
        self.shared.controls.operate(control, input);
    }

    /// The value of a control.
    pub fn control(&self, control: &ControlKey) -> Option<ControlValue> {
        self.shared.controls.value(control)
    }

    /// What has changed about controls, given the generation and the number of changes that are
    /// known already.
    pub fn control_changes(&self, generation: u64, changes: u64) -> ControlChanges {
        self.shared.controls.changes_since(generation, changes)
    }

    /// The latest frame.
    pub fn frame(&self) -> Arc<Frame> {
        self.shared.engine.frame()
    }

    /// The outputs, in the order of the manifest.
    pub fn outputs(&self) -> Vec<OutputInfo> {
        self.shared.outputs.lock().unwrap().info()
    }

    /// Enables or disables an output until the manifest says otherwise. `json` is how the output is
    /// written in the manifest.
    pub fn set_output_enabled(&self, index: usize, json: &Value, enabled: bool) {
        let mut outputs = self.shared.outputs.lock().unwrap();
        outputs.set_enabled(index, json, enabled);
    }

    /// Whether any output may send.
    pub fn outputs_enabled(&self) -> bool {
        self.shared.outputs.lock().unwrap().all_enabled()
    }

    /// Enables or disables all outputs at once. Those disabled individually stay so.
    pub fn set_outputs_enabled(&self, enabled: bool) {
        self.shared.outputs.lock().unwrap().set_all_enabled(enabled);
    }

    pub fn blackout(&self) -> bool {
        self.shared.engine.blackout()
    }

    /// While on, every channel is zero.
    pub fn set_blackout(&self, on: bool) {
        self.shared.engine.set_blackout(on);
    }

    /// Whether the outputs come from this machine's overrides, and not from `iridian.json`.
    pub fn outputs_overridden(&self) -> bool {
        self.shared.outputs.lock().unwrap().overridden
    }

    /// The Art-Net nodes that have been found.
    pub fn artnet_nodes(&self) -> Vec<Node> {
        self.shared.outputs.lock().unwrap().artnet_nodes()
    }

    pub fn engine_stats(&self) -> LoopStats {
        self.shared.engine.stats()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn frame_rate(manifest: &Manifest) -> FrameRate {
    // Already checked, with the same limits.
    FrameRate::new(manifest.frame_rate).unwrap_or_default()
}

fn problem(message: String) -> ScriptError {
    ScriptError {
        message,
        location: None,
        stack: vec![],
    }
}

/// The values that controls start with.
type KeptControls = HashMap<ControlKey, ControlValue>;

/// Decides which version of the code is running.
struct Controller {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    cache: TranspileCache,
    generation: u64,
    restart_after: Duration,
    /// Has types checked in the background.
    check_types: Box<dyn Fn() + Send>,
    /// Whether what runs is not the code on disk, as that could not be loaded.
    outdated: bool,
    /// The entry point of the latest load. Nothing if the manifest was invalid.
    entry: Option<String>,
    loading: Option<Loading>,
    /// The version of the code that the show is from.
    running: Option<Running>,
}

struct Running {
    generation: u64,
    _script: Script,
    code: Arc<Code>,
    entry: String,
    since: Instant,
    /// By itself.
    stopped: bool,
}

struct Loading {
    script: Script,
    entry: String,
    started: Instant,
    /// How often the values of controls had changed by then.
    changes: u64,
    /// Whether this is the code that was running before, and not that on disk.
    restart: bool,
}

impl Controller {
    fn run(mut self, messages: Receiver<Message>) {
        for message in messages {
            match message {
                Message::Reload => self.reload(),
                Message::Manifest => self.manifest_changed(),
                Message::Loaded { generation, result } if generation == self.generation => {
                    self.loaded(result);
                }
                // Of a load that has since been replaced by another.
                Message::Loaded { .. } => {}
                Message::Commands {
                    generation,
                    commands,
                } if self.is_running(generation) => self.execute(&commands),
                Message::Stopped { generation, error } if self.is_running(generation) => {
                    self.stopped(&error);
                }
                // Of code that has since been replaced.
                Message::Commands { .. } | Message::Stopped { .. } => {}
                Message::Stop => return,
            }
        }
    }

    fn reload(&mut self) {
        // If one is still loading, it is out of date.
        self.loading = None;
        self.generation += 1;
        (self.check_types)();
        let started = Instant::now();
        let (kept, changes) = self.shared.controls.snapshot();
        let (script, entry) = match self.start_from_disk(kept) {
            Ok(started) => started,
            Err(error) => return self.failed(&error),
        };
        self.loading = Some(Loading {
            script,
            entry,
            started,
            changes,
            restart: false,
        });
        self.shared.script.lock().unwrap().state = ScriptState::Loading;
    }

    /// Starts the code that was running again, if it has stopped by itself. Returns whether it does.
    fn restart(&mut self) -> bool {
        let Some(running) = &self.running else {
            return false;
        };
        let worked = running.since.elapsed() >= self.restart_after;
        if !running.stopped || !worked || self.loading.is_some() {
            return false;
        }
        let (entry, code) = (running.entry.clone(), running.code.clone());
        self.generation += 1;
        let (kept, changes) = self.shared.controls.snapshot();
        let Ok(script) = self.start(entry.clone(), Some(code), kept) else {
            return false;
        };
        let message = "Starting the code that was running again";
        self.shared.log.write(LogLevel::Warn, message);
        self.loading = Some(Loading {
            script,
            entry,
            started: Instant::now(),
            changes,
            restart: true,
        });
        true
    }

    /// Applies a change to the manifest, without running the code again unless that is needed.
    fn manifest_changed(&mut self) {
        match Manifest::load(&self.shared.project) {
            Ok(manifest) if self.entry.as_ref() == Some(&manifest.entry) => self.apply(&manifest),
            _ => self.reload(),
        }
    }

    fn apply(&self, manifest: &Manifest) {
        let shared = &self.shared;
        shared.engine.set_rate(frame_rate(manifest));
        shared.persist_state.store(manifest.persist_state, SeqCst);
        let mut outputs = shared.outputs.lock().unwrap();
        outputs.apply(manifest, &shared.project, &shared.log);
    }

    fn start_from_disk(&mut self, kept: KeptControls) -> Result<(Script, String), ScriptError> {
        self.entry = None;
        let project = self.shared.project.clone();
        let manifest = Manifest::load(&project).map_err(|e| problem(e.to_string()))?;
        self.apply(&manifest);
        self.entry = Some(manifest.entry.clone());
        let script = self.start(manifest.entry.clone(), None, kept)?;
        Ok((script, manifest.entry))
    }

    /// Starts to load the project's files, or other code instead.
    fn start(
        &self,
        entry: String,
        code: Option<Arc<Code>>,
        kept: KeptControls,
    ) -> Result<Script, ScriptError> {
        let generation = self.generation;
        let options = ScriptOptions {
            project: self.shared.project.clone(),
            entry,
            cache: self.cache.clone(),
            code,
            load_limit: LOAD_LIMIT,
            frame_limit: FRAME_LIMIT,
            frame_budget: FRAME_BUDGET,
            time: Arc::new({
                let frames = self.shared.frames.clone();
                move || Duration::from_nanos(frames.next.load(SeqCst))
            }),
            kept: Arc::new(move |key, control| start_value(control, kept.get(key).cloned())),
            log: Arc::new({
                let log = self.shared.log.clone();
                move |entry| log.script(entry)
            }),
        };
        let messages = self.messages.clone();
        Script::start(options, move |result| {
            let _ = messages.send(Message::Loaded { generation, result });
        })
        .map_err(|e| problem(format!("Could not start the script: {e}")))
    }

    fn loaded(&mut self, result: Result<Loaded, ScriptError>) {
        let Some(loading) = self.loading.take() else {
            return;
        };
        let restart = loading.restart;
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) if restart => return self.restart_failed(&error),
            Err(error) => return self.failed(&error),
        };
        let show = match ShowGraph::build(&loaded.declarations) {
            Ok(show) => show,
            Err(problems) => {
                for problem in problems {
                    self.shared.log.problem(problem);
                }
                return self.keep_going();
            }
        };
        let diff = show
            .changes_since(&self.shared.engine.show().graph)
            .to_string();
        let surfaces = show.surfaces.clone();
        let ticker = self.commit(show, &loading.script, &loaded);
        self.shared.controls.commit(
            self.generation,
            surfaces,
            loaded.controls,
            loading.changes,
            loading.script.inbox(),
            loading.restart,
        );
        self.shared.frames.ticker.store(Some(Arc::new(ticker)));
        self.running = Some(Running {
            generation: self.generation,
            _script: loading.script,
            code: loaded.code,
            entry: loading.entry,
            since: Instant::now(),
            stopped: false,
        });
        // What it did when it was first loaded may have been undone on purpose.
        if !restart {
            self.execute(&loaded.declarations.commands);
        }

        let load_time = loading.started.elapsed();
        self.outdated &= restart;
        *self.shared.script.lock().unwrap() = ScriptStatus {
            state: match self.outdated {
                true => ScriptState::Failed,
                false => ScriptState::Running,
            },
            load_time: Some(load_time),
            frame_time: Duration::ZERO,
            type_errors: 0,
        };
        let mut message = format!("Loaded in {:.0} ms", load_time.as_secs_f64() * 1e3);
        if !diff.is_empty() {
            message += &format!(": {diff}");
        }
        self.shared.log.write(LogLevel::Info, message);
    }

    /// Starts to output a show. Returns what its code is told of frames with.
    fn commit(&self, show: ShowGraph, script: &Script, loaded: &Loaded) -> Ticker {
        let show = self.shared.engine.commit(show);
        // If the code hangs, what it is given here is never dropped, so it must not be able to keep
        // the session open.
        let generation = self.generation;
        let log = self.shared.log.clone();
        let frames = self.shared.frames.clone();
        let controls = self.shared.controls.clone();
        let messages = self.messages.clone();
        let stopped = messages.clone();
        let mut places = Places::new(show.graph.clone(), &loaded.targets);
        script.run(
            move |update| {
                let problem = |message| log.write(LogLevel::Error, message);
                show.set_overlay(places.overlay(&update, problem));
                controls.changed_by_code(generation, update.last_input, &update.controls);
                frames.add_cost(update.duration);
                if !update.commands.is_empty() {
                    let commands = update.commands;
                    let _ = messages.send(Message::Commands {
                        generation,
                        commands,
                    });
                }
            },
            move |error| {
                let _ = stopped.send(Message::Stopped { generation, error });
            },
        )
    }

    fn execute(&self, commands: &[Command]) {
        for command in commands {
            match command {
                Command::Blackout { on } => self.shared.engine.set_blackout(*on),
            }
        }
    }

    fn is_running(&self, generation: u64) -> bool {
        let running = self.running.as_ref();
        running.is_some_and(|running| running.generation == generation)
    }

    fn stopped(&mut self, error: &ScriptError) {
        self.shared.log.script_error(error);
        if let Some(running) = &mut self.running {
            running.stopped = true;
        }
        let restarting = self.restart();
        let mut script = self.shared.script.lock().unwrap();
        // Otherwise there is newer code on disk, and how that is doing matters more.
        if script.state == ScriptState::Running && !restarting {
            script.state = ScriptState::Stopped;
        }
    }

    fn restart_failed(&self, error: &ScriptError) {
        self.shared.log.script_error(error);
        let mut script = self.shared.script.lock().unwrap();
        if script.state == ScriptState::Running {
            script.state = ScriptState::Stopped;
        }
    }

    fn failed(&mut self, error: &ScriptError) {
        self.shared.log.script_error(error);
        self.keep_going();
    }

    fn keep_going(&mut self) {
        self.outdated = true;
        let running = match &self.running {
            Some(running) if running.stopped => "Everything keeps the value it has",
            Some(_) => "The last version that worked is still running",
            None => "Nothing is running yet",
        };
        self.shared.log.write(LogLevel::Warn, running);
        self.shared.script.lock().unwrap().state = ScriptState::Failed;
        // It may have stopped while this was loading.
        self.restart();
    }
}
