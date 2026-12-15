//! An open project.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use arc_swap::{ArcSwap, ArcSwapOption};
use iridian_core::{
    ControlKey, Frame, Place, Problem, ShowGraph, UniverseId,
    control::{ControlInput, ControlValue},
    playback::{Applied, Moment, PlaybackCommand, SavedPlayback},
    show::Command,
};
use iridian_engine::{Engine, FrameRate, LoopStats, Sent, make_current_thread_realtime};
use iridian_import::model::Model;
use iridian_io_dmx::{
    Outputs,
    artnet::Node,
    rdm::{Setting, Uid},
};
use iridian_project::{MANIFEST_FILE, Manifest, ManifestError, STATE_FILE, SavedState, Watcher};
use iridian_script::{
    Code, FRAME_BUDGET, FRAME_LIMIT, LOAD_LIMIT, Loaded, LogLevel, MidiState, OscState, Script,
    ScriptError, ScriptOptions, Ticker, TranspileCache,
};

use serde_json::Value;

use crate::{
    ControlChanges, LockedCode, Log, OutputInfo, RdmInfo, Recovery, TypeChecker,
    checks::Checks,
    controls::{Controls, start_value},
    frames::Places,
    hearing::Hearing,
    inputs::{Inputs, KnownInputs},
    lock::{self, FileChange, Files, LockStatus},
    models::{self, ModelInfo, Models},
    outputs::OutputManager,
    saver::Saver,
    sync::{Situation, Sync},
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
    /// The code on disk is running, or with Show Lock an older version.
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
    /// How the show was doing, if it is to carry on from there.
    pub recovery: Option<Arc<Recovery>>,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            outputs_enabled: true,
            restart_after: Duration::from_secs(10),
            type_checker: None,
            recovery: None,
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
        result: Box<Result<Loaded, ScriptError>>,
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
    /// Turns Show Lock on or off.
    Lock(bool),
    /// Has the changes applied that were made since Show Lock was turned on.
    Apply,
    /// Changes to files load nothing until released.
    Hold,
    /// Loads what changed while held, or in any case if `reload`.
    Release {
        reload: bool,
    },
    /// The types of those changes have been checked.
    Checked {
        /// Which attempt to apply them this is about.
        attempt: u64,
        result: io::Result<Vec<Problem>>,
    },
    Stop,
}

/// About Show Lock, for everybody to see.
#[derive(Default)]
struct Lock {
    status: LockStatus,
    changes: Vec<FileChange>,
    /// What is running, if Show Lock is on.
    code: Option<Arc<LockedCode>>,
}

struct Shared {
    project: PathBuf,
    name: String,
    engine: Engine,
    outputs: Mutex<OutputManager>,
    /// The same, for when there is no time to wait.
    switch: Arc<Outputs>,
    log: Arc<Log>,
    script: Mutex<ScriptStatus>,
    frames: Arc<Frames>,
    controls: Arc<Controls>,
    inputs: Inputs,
    hearing: Arc<Hearing>,
    lock: Mutex<Lock>,
    /// Whether the values of controls are kept between launches.
    persist_state: Arc<AtomicBool>,
    /// How often the code has been loaded from disk.
    loads: AtomicU64,
    /// Counts up each time loading is done, whether it worked or not, unless held.
    settled: AtomicU64,
    /// What is to be carried on from, once some code runs.
    recovery: Mutex<Option<Arc<Recovery>>>,
}

/// How many reasons why changes were not applied are logged.
const MOST_REPORTED: usize = 20;

/// How much of the average the last frame makes up.
const SMOOTHING: f64 = 0.1;

/// How the engine tells the running code about frames.
#[derive(Default)]
struct Frames {
    /// The next frame.
    next: ArcSwap<Moment>,
    /// How long the code takes to compute one on average, in nanoseconds.
    cost: AtomicU64,
    /// What to tell the code with, and which version of it that is. Nothing until there is code.
    ticker: ArcSwapOption<(u64, Ticker)>,
}

impl Frames {
    fn add_cost(&self, duration: Duration) {
        let before = self.cost.load(SeqCst) as f64;
        let cost = before + (duration.as_nanos() as f64 - before) * SMOOTHING;
        self.cost.store(cost as u64, SeqCst);
    }

    /// Called by the engine, so this does not wait.
    fn tick(&self, next: Moment) {
        if let Some((generation, ticker)) = self.ticker.load().as_deref() {
            ticker.tick(moment_for(*generation, next.clone()));
        }
        self.next.store(Arc::new(next));
    }
}

/// What a version of the code is told of a moment. Commands of earlier ones are not its own.
fn moment_for(generation: u64, mut moment: Moment) -> Moment {
    if moment.applied.generation != generation {
        moment.applied = Applied { generation, seq: 0 };
    }
    moment
}

/// What must work whatever else is going on, also while the project is being closed. It never waits for
/// anything, and does nothing once the project is closed.
#[derive(Clone)]
pub struct PanicControls(Weak<Shared>);

impl PanicControls {
    pub fn blackout(&self) -> bool {
        let shared = self.0.upgrade();
        shared.is_some_and(|shared| shared.engine.blackout())
    }

    /// As for the session.
    pub fn set_blackout(&self, on: bool) {
        if let Some(shared) = self.0.upgrade() {
            shared.engine.set_blackout(on);
        }
    }

    /// Likewise.
    pub fn release_all(&self) {
        if let Some(shared) = self.0.upgrade() {
            let command = PlaybackCommand::ReleaseAll { fade: 0.0 };
            shared.engine.commands().send(command, None);
        }
    }

    /// Likewise.
    pub fn set_outputs_enabled(&self, enabled: bool) {
        if let Some(shared) = self.0.upgrade() {
            shared.switch.set_enabled(enabled);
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
    sync: Option<Sync>,
    checks: Option<Checks>,
    models: Models,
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
        let recovery = options.recovery.clone();
        let manifest = match recovery.as_deref().and_then(locked_manifest) {
            Some(manifest) => manifest,
            None => Manifest::load(&project)?,
        };
        let outputs = Arc::new(Outputs::with_threads(hurry));
        outputs.set_enabled(options.outputs_enabled);
        let mut manager = OutputManager::new(outputs.clone());
        manager.apply(&manifest, &project, &log);
        let frames = Arc::new(Frames::default());
        let switch = outputs.clone();
        let publish = {
            let frames = frames.clone();
            move |frame, _, next| {
                outputs.publish(frame);
                frames.tick(next);
            }
        };
        let engine = Engine::start(frame_rate(&manifest), publish).map_err(OpenError::Engine)?;
        let shared = Arc::new(Shared {
            project,
            name: manifest.name,
            hearing: Arc::new(Hearing::new(engine.commands())),
            engine,
            outputs: Mutex::new(manager),
            switch,
            inputs: Inputs::new(log.clone()),
            log,
            script: Mutex::default(),
            frames,
            controls: Arc::default(),
            lock: Mutex::default(),
            persist_state: Arc::new(manifest.persist_state.into()),
            loads: AtomicU64::new(0),
            settled: AtomicU64::new(0),
            recovery: Mutex::new(recovery.clone()),
        });
        shared
            .engine
            .set_blackout(recovery.as_ref().is_some_and(|recovery| recovery.blackout));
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
        if let Some(recovery) = &recovery {
            shared.controls.restore(&recovery.controls);
        }
        let saver = Saver::start(
            &shared.project,
            shared.controls.clone(),
            shared.persist_state.clone(),
            shared.log.clone(),
            saved,
        )
        .map_err(OpenError::Engine)?;
        let type_checker = options.type_checker;
        let checks = type_checker
            .clone()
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
            type_checker,
            locked: None,
            entry: None,
            outdated: false,
            loading: None,
            running: None,
            recovered: recovery.as_ref().and_then(|recovery| recovery.code.clone()),
            lock_next: recovery.is_some_and(|recovery| recovery.locked),
            held: false,
            held_changes: None,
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
        let network = {
            let shared = Arc::downgrade(&shared);
            move || match shared.upgrade() {
                Some(shared) => shared.outputs.lock().unwrap().artnet(),
                None => Err(io::ErrorKind::NotConnected.into()),
            }
        };
        // Until it turns out that it is not.
        shared.engine.commands().audio_available(true);
        let now = {
            let shared = Arc::downgrade(&shared);
            move || {
                let shared = shared.upgrade()?;
                Some((shared.engine.epoch(), shared.frames.next.load_full()))
            }
        };
        let sync = Sync::start(
            shared.engine.commands(),
            shared.log.clone(),
            network,
            shared.hearing.clone(),
            now,
            {
                // Not all of it, as that has to end with the session.
                let shared = Arc::downgrade(&shared);
                move || {
                    let shared = shared.upgrade()?;
                    let show = shared.engine.show();
                    Some(Situation {
                        moment: shared.frames.next.load_full(),
                        transport: show.graph.transport.clone(),
                        tracks: show.graph.tracks.clone(),
                        project: shared.project.clone(),
                        inputs: shared.inputs.config(),
                    })
                }
            },
        )
        .map_err(OpenError::Engine)?;
        let models = Models::start(shared.project.clone(), shared.log.clone(), {
            let shared = Arc::downgrade(&shared);
            move || {
                let shared = shared.upgrade()?;
                // Before the show, as that is replaced first.
                let loads = shared.loads.load(SeqCst);
                Some(models::Situation {
                    show: shared.engine.show().graph.clone(),
                    loads,
                    locked: shared.lock.lock().unwrap().status.locked,
                })
            }
        })
        .map_err(OpenError::Engine)?;
        let session = Self {
            shared,
            models,
            sync: Some(sync),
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

    /// Loads the code again, unless Show Lock is on. If that fails, the version that is running
    /// carries on.
    pub fn reload(&self) {
        let _ = self.messages.send(Message::Reload);
    }

    /// Turns Show Lock on or off. While it is on, changes to files do nothing until they are applied.
    /// It cannot be turned on until some code runs.
    pub fn set_locked(&self, locked: bool) {
        let _ = self.messages.send(Message::Lock(locked));
    }

    /// Applies the changes made since Show Lock was turned on, if nothing is wrong with them. Until
    /// that is certain, the code that is running carries on.
    pub fn apply_changes(&self) {
        let _ = self.messages.send(Message::Apply);
    }

    /// Changes to files load nothing until [`Session::release_reloads`], so that changes to several
    /// files load at once. Show Lock goes on as before.
    pub fn hold_reloads(&self) {
        let _ = self.messages.send(Message::Hold);
    }

    /// Loads what changed since [`Session::hold_reloads`], and in any case if `reload`.
    pub fn release_reloads(&self, reload: bool) {
        let _ = self.messages.send(Message::Release { reload });
    }

    /// Counts up each time loading is done, whether it worked or not, while not held.
    pub fn settled(&self) -> u64 {
        self.shared.settled.load(SeqCst)
    }

    pub fn lock(&self) -> LockStatus {
        self.shared.lock.lock().unwrap().status.clone()
    }

    /// What is needed to carry on from here if Iridian ends unexpectedly.
    pub fn recovery(&self) -> Recovery {
        // Until it has been carried on from, nothing better is known.
        if let Some(recovery) = &*self.shared.recovery.lock().unwrap() {
            return Recovery::clone(recovery);
        }
        let lock = self.shared.lock.lock().unwrap();
        let (locked, code) = (lock.status.locked, lock.code.clone());
        drop(lock);
        Recovery {
            playback: SavedPlayback::from(&*self.playback()),
            controls: self.shared.controls.to_save(),
            blackout: self.blackout(),
            locked,
            code,
        }
    }

    /// The changes that Show Lock has not applied.
    pub fn pending_changes(&self) -> Vec<FileChange> {
        self.shared.lock.lock().unwrap().changes.clone()
    }

    /// The type errors of the code on disk.
    pub fn type_errors(&self) -> Vec<Problem> {
        self.checks.as_ref().map(Checks::errors).unwrap_or_default()
    }

    /// What controls start with in a run offline: their values now, as when the code is loaded
    /// again.
    pub fn kept_values(&self) -> Arc<iridian_script::KeptValues> {
        let (controls, _) = self.shared.controls.snapshot();
        Arc::new(move |key, control| start_value(control, controls.get(key).cloned()))
    }

    /// How far type checks have got, as `Checks::progress` says, if types are checked.
    pub fn type_checks(&self) -> Option<(u64, u64)> {
        self.checks.as_ref().map(Checks::progress)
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
    pub fn sent(&self) -> (Arc<ShowGraph>, Arc<Sent>) {
        let show = self.shared.engine.show();
        (show.graph.clone(), show.sent())
    }

    /// The 3D models on the stage.
    pub fn models(&self) -> Vec<ModelInfo> {
        self.models.info()
    }

    /// One of them, by its number.
    pub fn model(&self, number: u64) -> Option<Arc<Model>> {
        self.models.get(number)
    }

    /// How what is being played is doing, as of the next frame.
    pub fn playback(&self) -> Arc<Moment> {
        self.shared.frames.next.load_full()
    }

    /// Starts or stops an effect, has a cue stack go, and so on. Works even if the code does not.
    pub fn play(&self, command: PlaybackCommand) {
        // Looping is for previews while programming, not for a show.
        if matches!(command, PlaybackCommand::TransportLoop { .. }) && self.lock().locked {
            let message = "Sections cannot be looped in Show Lock";
            return self.shared.log.write(LogLevel::Warn, message);
        }
        self.shared.engine.commands().send(command, None);
    }

    /// Stops all effects, and takes back everything that cue stacks set or that was set by hand, at
    /// once.
    pub fn release_all(&self) {
        self.play(PlaybackCommand::ReleaseAll { fade: 0.0 });
    }

    pub fn panic_controls(&self) -> PanicControls {
        PanicControls(Arc::downgrade(&self.shared))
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

    /// The RDM devices of each output that can have some.
    pub fn rdm(&self) -> Vec<RdmInfo> {
        self.shared.outputs.lock().unwrap().rdm()
    }

    /// Looks for RDM devices on all outputs that are enabled. This changes nothing on them.
    pub fn search_rdm(&self) {
        self.shared.outputs.lock().unwrap().search_rdm();
    }

    /// Changes something on an RDM device.
    pub fn set_rdm(&self, universe: UniverseId, uid: Uid, setting: Setting) -> Result<(), String> {
        let outputs = self.shared.outputs.lock().unwrap();
        outputs.tell_rdm(universe, uid, Some(setting))
    }

    /// Asks an RDM device about itself again.
    pub fn read_rdm(&self, universe: UniverseId, uid: Uid) -> Result<(), String> {
        let outputs = self.shared.outputs.lock().unwrap();
        outputs.tell_rdm(universe, uid, None)
    }

    pub fn engine_stats(&self) -> LoopStats {
        self.shared.engine.stats()
    }

    /// How long the engine has for each frame.
    pub fn frame_period(&self) -> Duration {
        self.shared.engine.rate().period()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.sync = None;
        let _ = self.messages.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The manifest that was used, if Show Lock was on.
fn locked_manifest(recovery: &Recovery) -> Option<Manifest> {
    let files = &recovery.code.as_ref()?.files;
    files.contains_key(MANIFEST_FILE).then_some(())?;
    Manifest::from_texts(|file| files.get(file).map(String::as_str)).ok()
}

/// Has the system run the current thread, which is an output's, as soon as there is a frame for it. Frames
/// that are computed on time are of no use if they are sent late.
fn hurry() {
    // Without it, it still works, only less punctually.
    let _ = make_current_thread_realtime(FrameRate::default().period());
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

/// What new code starts with.
struct KnownState {
    /// The values of controls.
    controls: HashMap<ControlKey, ControlValue>,
    midi: HashMap<String, MidiState>,
    osc: HashMap<String, OscState>,
}

/// Decides which version of the code is running.
struct Controller {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    cache: TranspileCache,
    generation: u64,
    restart_after: Duration,
    /// Has types checked in the background.
    check_types: Box<dyn Fn() + Send>,
    type_checker: Option<TypeChecker>,
    /// Nothing while Show Lock is off.
    locked: Option<Locked>,
    /// Whether what runs is not the code on disk, as that could not be loaded.
    outdated: bool,
    /// The entry point of the latest load. Nothing if the manifest was invalid.
    entry: Option<String>,
    loading: Option<Loading>,
    /// The version of the code that the show is from.
    running: Option<Running>,
    /// What ran with Show Lock on before Iridian ended unexpectedly, until it is loaded.
    recovered: Option<Arc<LockedCode>>,
    /// Whether to turn Show Lock on once some code runs.
    lock_next: bool,
    /// Whether changes to files wait to be loaded.
    held: bool,
    /// Whether anything changed while held: `false` if only the manifest.
    held_changes: Option<bool>,
}

struct Locked {
    /// What is running.
    files: Files,
    /// Counts up with each attempt to apply changes.
    attempt: u64,
    /// What is being applied, until its types have been checked.
    checking: Option<Files>,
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
    /// How much had happened to inputs by then.
    inputs: u64,
    /// Whether this is the code that was running before, and not that on disk.
    restart: bool,
    /// Whether this is what ran before Iridian ended unexpectedly.
    recovered: bool,
    /// The changes that this is meant to apply, if Show Lock is on.
    apply: Option<Staged>,
}

/// Changes while they are being checked.
struct Staged {
    files: Files,
    manifest: Manifest,
}

impl Controller {
    fn run(mut self, messages: Receiver<Message>) {
        for message in messages {
            // Whether loading may be done after this.
            let mut settles = match &message {
                Message::Reload | Message::Manifest => true,
                Message::Loaded { generation, .. } => *generation == self.generation,
                _ => false,
            };
            match message {
                Message::Reload | Message::Manifest if self.locked.is_some() => {
                    (self.check_types)();
                    self.update_pending();
                }
                Message::Reload if self.held => self.held_changes = Some(true),
                Message::Manifest if self.held => {
                    self.held_changes.get_or_insert(false);
                }
                Message::Hold => self.held = true,
                Message::Release { reload } => settles = self.release(reload),
                Message::Reload => self.reload(),
                Message::Manifest => self.manifest_changed(),
                Message::Lock(locked) => self.set_locked(locked),
                Message::Apply => self.apply_changes(),
                Message::Checked { attempt, result } => self.checked(attempt, result),
                Message::Loaded { generation, result } if generation == self.generation => {
                    self.loaded(*result);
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
            if settles && !self.held && self.loading.is_none() {
                self.shared.settled.fetch_add(1, SeqCst);
            }
        }
    }

    /// Returns whether anything was loaded or changed.
    fn release(&mut self, reload: bool) -> bool {
        self.held = false;
        let changes = self.held_changes.take();
        if self.locked.is_some() {
            // Show Lock already knew about them.
            false
        } else if reload || changes == Some(true) {
            self.reload();
            true
        } else if changes == Some(false) {
            self.manifest_changed();
            true
        } else {
            false
        }
    }

    fn reload(&mut self) {
        if let Some(code) = self.recovered.take()
            && self.recover(&code)
        {
            return;
        }
        // If one is still loading, it is out of date.
        self.loading = None;
        self.generation += 1;
        (self.check_types)();
        let started = Instant::now();
        let (known, changes, inputs) = self.known();
        let (script, entry) = match self.start_from_disk(known) {
            Ok(started) => started,
            Err(error) => return self.failed(&error),
        };
        self.loading = Some(Loading {
            script,
            entry,
            started,
            changes,
            inputs,
            restart: false,
            recovered: false,
            apply: None,
        });
        self.shared.script.lock().unwrap().state = ScriptState::Loading;
    }

    /// Starts what ran with Show Lock on before Iridian ended unexpectedly. Returns whether it does.
    fn recover(&mut self, saved: &Arc<LockedCode>) -> bool {
        self.generation += 1;
        (self.check_types)();
        let recovery = self.shared.recovery.lock().unwrap().clone();
        if let Some(manifest) = recovery.as_deref().and_then(locked_manifest) {
            self.apply(&manifest);
        }
        let (known, changes, inputs) = self.known();
        let code = Arc::new(saved.code.clone());
        let Ok(script) = self.start(saved.entry.clone(), Some(code), known) else {
            return false;
        };
        self.entry = Some(saved.entry.clone());
        self.locked = Some(Locked {
            files: saved.files.clone(),
            attempt: 0,
            checking: None,
        });
        let mut lock = self.shared.lock.lock().unwrap();
        lock.status.locked = true;
        lock.code = Some(saved.clone());
        drop(lock);
        self.lock_next = false;
        self.loading = Some(Loading {
            script,
            entry: saved.entry.clone(),
            started: Instant::now(),
            changes,
            inputs,
            restart: false,
            recovered: true,
            apply: None,
        });
        self.shared.script.lock().unwrap().state = ScriptState::Loading;
        self.update_pending();
        true
    }

    /// What ran before does not work any more, for example because it is from another version of Iridian. What
    /// is on disk may.
    fn not_recovered(&mut self, error: &str) {
        let message = format!(
            "What was running with Show Lock on could not be loaded, so what is on disk is loaded instead: {error}"
        );
        self.shared.log.write(LogLevel::Error, message);
        self.locked = None;
        *self.shared.lock.lock().unwrap() = Lock::default();
        self.lock_next = true;
        self.reload();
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
        let (known, changes, inputs) = self.known();
        let Ok(script) = self.start(entry.clone(), Some(code), known) else {
            return false;
        };
        let message = "Starting the code that was running again";
        self.shared.log.write(LogLevel::Warn, message);
        self.loading = Some(Loading {
            script,
            entry,
            started: Instant::now(),
            changes,
            inputs,
            restart: true,
            recovered: false,
            apply: None,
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
        shared.inputs.apply(&manifest.inputs);
        let mut outputs = shared.outputs.lock().unwrap();
        outputs.apply(manifest, &shared.project, &shared.log);
    }

    /// What is known now, and how much had happened to controls and to inputs.
    fn known(&self) -> (KnownState, u64, u64) {
        let (controls, changes) = self.shared.controls.snapshot();
        let KnownInputs {
            midi,
            osc,
            changes: inputs,
        } = self.shared.inputs.snapshot();
        (
            KnownState {
                controls,
                midi,
                osc,
            },
            changes,
            inputs,
        )
    }

    fn start_from_disk(&mut self, known: KnownState) -> Result<(Script, String), ScriptError> {
        self.entry = None;
        let project = self.shared.project.clone();
        let manifest = Manifest::load(&project).map_err(|e| problem(e.to_string()))?;
        self.apply(&manifest);
        self.entry = Some(manifest.entry.clone());
        let script = self.start(manifest.entry.clone(), None, known)?;
        Ok((script, manifest.entry))
    }

    /// Starts to load the project's files, or other code instead.
    fn start(
        &self,
        entry: String,
        code: Option<Arc<Code>>,
        known: KnownState,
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
            now: Arc::new({
                let frames = self.shared.frames.clone();
                move || moment_for(generation, Moment::clone(&frames.next.load()))
            }),
            kept: Arc::new(move |key, control| {
                start_value(control, known.controls.get(key).cloned())
            }),
            midi: Arc::new(move |name| known.midi.get(name).cloned().unwrap_or_default()),
            osc: Arc::new(move |address| known.osc.get(address).cloned()),
            audio: Arc::new({
                let hearing = self.shared.hearing.clone();
                move || hearing.features()
            }),
            log: Arc::new({
                let log = self.shared.log.clone();
                move |entry| log.script(entry)
            }),
        };
        let messages = self.messages.clone();
        Script::start(options, move |result| {
            let _ = messages.send(Message::Loaded {
                generation,
                result: Box::new(result),
            });
        })
        .map_err(|e| problem(format!("Could not start the script: {e}")))
    }

    fn loaded(&mut self, result: Result<Loaded, ScriptError>) {
        let Some(loading) = self.loading.take() else {
            return;
        };
        let restart = loading.restart;
        let applying = loading.apply.is_some();
        let recovered = loading.recovered;
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) if applying => {
                let problem = Problem {
                    message: error.message,
                    location: error.location,
                };
                return self.not_applied(vec![problem]);
            }
            Err(error) if recovered => return self.not_recovered(&error.message),
            Err(error) if restart => return self.restart_failed(&error),
            Err(error) => return self.failed(&error),
        };
        let show = match ShowGraph::build(&loaded.declarations) {
            Ok(show) => show,
            Err(problems) if applying => return self.not_applied(problems),
            Err(problems) if recovered => {
                let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
                return self.not_recovered(&problems.join(". "));
            }
            Err(problems) => {
                for problem in problems {
                    self.shared.log.problem(problem);
                }
                return self.keep_going();
            }
        };
        if let Some(staged) = loading.apply {
            // What was checked must be what runs.
            let project = &self.shared.project;
            let same = |(file, text): (String, &str)| {
                file.contains("node_modules/") || staged.files.get(&file).is_none_or(|t| t == text)
            };
            if lock::read_files(project) != staged.files || !loaded.code.files(project).all(same) {
                return self.not_applied(vec![Problem {
                    message: "Files were changed while they were being checked. Apply them again"
                        .into(),
                    location: None,
                }]);
            }
            self.entry = Some(staged.manifest.entry.clone());
            self.apply(&staged.manifest);
            if let Some(locked) = &mut self.locked {
                locked.files = staged.files;
            }
        }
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
        self.shared.inputs.commit(
            self.generation,
            loaded.declarations.midi.clone(),
            loaded.declarations.osc,
            loading.script.inbox(),
            loading.inputs,
            loading.restart,
        );
        self.shared
            .frames
            .ticker
            .store(Some(Arc::new((self.generation, ticker))));
        self.running = Some(Running {
            generation: self.generation,
            _script: loading.script,
            code: loaded.code,
            entry: loading.entry,
            since: Instant::now(),
            stopped: false,
        });
        if applying {
            self.save_locked();
        }
        // What it did when it was first loaded may have been undone on purpose.
        if !restart {
            self.shared.loads.fetch_add(1, SeqCst);
            self.execute(&loaded.declarations.commands);
        }
        // After that, as it is about what came later.
        let recovery = self.shared.recovery.lock().unwrap().clone();
        if let Some(recovery) = recovery {
            let playback = Arc::new(recovery.playback.clone());
            let commands = self.shared.engine.commands();
            commands.send(PlaybackCommand::Restore(playback), None);
            self.shared.engine.set_blackout(recovery.blackout);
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
        let verb = if applying { "Applied" } else { "Loaded" };
        let mut message = format!("{verb} in {:.0} ms", load_time.as_secs_f64() * 1e3);
        if !diff.is_empty() {
            message += &format!(": {diff}");
        }
        self.shared.log.write(LogLevel::Info, message);
        if applying {
            let mut lock = self.shared.lock.lock().unwrap();
            lock.status.applying = false;
            drop(lock);
            self.update_pending();
        }
        if std::mem::take(&mut self.lock_next) {
            self.set_locked(true);
        }
        *self.shared.recovery.lock().unwrap() = None;
    }

    fn set_locked(&mut self, locked: bool) {
        if locked == self.locked.is_some() {
            return;
        }
        let log = self.shared.log.clone();
        if !locked {
            self.locked = None;
            let lock = std::mem::take(&mut *self.shared.lock.lock().unwrap());
            log.write(LogLevel::Info, "Show Lock is off");
            if lock.status.applying || !lock.changes.is_empty() {
                self.reload();
            }
            return;
        }
        let Some(running) = &self.running else {
            let message = "Show Lock can be turned on once some code runs";
            return log.write(LogLevel::Warn, message);
        };
        let mut files = lock::read_files(&self.shared.project);
        // That can be older, if what is on disk could not be loaded.
        for (file, source) in running.code.files(&self.shared.project) {
            if !file.contains("node_modules/") {
                files.insert(file, source.into());
            }
        }
        self.locked = Some(Locked {
            files,
            attempt: 0,
            checking: None,
        });
        if self
            .loading
            .as_ref()
            .is_some_and(|loading| !loading.restart)
        {
            self.loading = None;
            self.generation += 1;
        }
        let mut script = self.shared.script.lock().unwrap();
        let stopped = self.running.as_ref().is_some_and(|running| running.stopped);
        script.state = match stopped {
            true => ScriptState::Stopped,
            false => ScriptState::Running,
        };
        drop(script);
        self.outdated = false;
        self.shared.lock.lock().unwrap().status.locked = true;
        self.save_locked();
        let commands = self.shared.engine.commands();
        commands.send(PlaybackCommand::TransportClearLoop, None);
        log.write(LogLevel::Info, "Show Lock is on");
        self.update_pending();
    }

    /// Makes known what is running, in case Iridian ends unexpectedly.
    fn save_locked(&self) {
        if let (Some(locked), Some(running)) = (&self.locked, &self.running) {
            let code = LockedCode {
                files: locked.files.clone(),
                entry: running.entry.clone(),
                code: Code::clone(&running.code),
            };
            self.shared.lock.lock().unwrap().code = Some(Arc::new(code));
        }
    }

    /// Finds out what has changed since Show Lock was turned on.
    fn update_pending(&self) {
        let Some(locked) = &self.locked else { return };
        let changes = lock::changes(&locked.files, &lock::read_files(&self.shared.project));
        let mut lock = self.shared.lock.lock().unwrap();
        if lock.changes != changes {
            // They are about something else.
            lock.status.problems.clear();
        }
        lock.status.pending = changes.iter().map(|change| change.file.clone()).collect();
        lock.changes = changes;
    }

    fn apply_changes(&mut self) {
        let mut lock = self.shared.lock.lock().unwrap();
        if lock.status.applying {
            return;
        }
        let Some(locked) = &mut self.locked else {
            return;
        };
        lock.status.applying = true;
        lock.status.problems.clear();
        drop(lock);
        locked.attempt += 1;
        locked.checking = Some(lock::read_files(&self.shared.project));
        let attempt = locked.attempt;
        let messages = self.messages.clone();
        let Some(checker) = self.type_checker.clone() else {
            return self.checked(attempt, Ok(Vec::new()));
        };
        let project = self.shared.project.clone();
        // Elsewhere, as code can have to be started again meanwhile.
        let check = move || {
            let result = checker.check(&project, || false);
            let _ = messages.send(Message::Checked { attempt, result });
        };
        let thread = std::thread::Builder::new().name("apply".into());
        if let Err(error) = thread.spawn(check) {
            self.checked(attempt, Err(error));
        }
    }

    /// Goes on to apply changes if there are no type errors.
    fn checked(&mut self, attempt: u64, result: io::Result<Vec<Problem>>) {
        let Some(locked) = &mut self.locked else {
            return;
        };
        if locked.attempt != attempt {
            return;
        }
        let Some(files) = locked.checking.take() else {
            return;
        };
        let problem = |message| Problem {
            message,
            location: None,
        };
        match result {
            Ok(problems) if problems.is_empty() => {}
            Ok(problems) => return self.not_applied(problems),
            Err(error) => {
                let message = format!("Types could not be checked: {error}");
                return self.not_applied(vec![problem(message)]);
            }
        }
        let manifest = match Manifest::load(&self.shared.project) {
            Ok(manifest) => manifest,
            Err(error) => return self.not_applied(vec![problem(error.to_string())]),
        };
        let started = Instant::now();
        let (known, changes, inputs) = self.known();
        self.loading = None;
        self.generation += 1;
        let entry = manifest.entry.clone();
        let script = match self.start(entry.clone(), None, known) {
            Ok(script) => script,
            Err(error) => return self.not_applied(vec![problem(error.message)]),
        };
        self.loading = Some(Loading {
            script,
            entry,
            started,
            changes,
            inputs,
            restart: false,
            recovered: false,
            apply: Some(Staged { files, manifest }),
        });
    }

    fn not_applied(&mut self, problems: Vec<Problem>) {
        for problem in problems.iter().take(MOST_REPORTED) {
            self.shared.log.problem(problem.clone());
        }
        let message = "The changes were not applied. What was running still is";
        self.shared.log.write(LogLevel::Warn, message);
        self.update_pending();
        let mut lock = self.shared.lock.lock().unwrap();
        lock.status.applying = false;
        lock.status.problems = problems;
        drop(lock);
        // It may have stopped meanwhile.
        self.restart();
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
        let seen = self.shared.inputs.seen();
        let engine = self.shared.engine.commands();
        let messages = self.messages.clone();
        let stopped = messages.clone();
        let places = Places::new(show.graph.clone(), &loaded.targets);
        // Only ever used by the script's thread.
        let places = Arc::new(Mutex::new(places));
        script.set_sent({
            let (show, places) = (show.clone(), places.clone());
            move |target| match places.lock().unwrap().get(target)? {
                Place::Attribute {
                    part, attribute, ..
                } => show.attribute(part, attribute),
                _ => None,
            }
        });
        script.run(
            move |update| {
                let problem = |message| log.write(LogLevel::Error, message);
                show.set_overlay(places.lock().unwrap().overlay(&update, problem));
                controls.changed_by_code(generation, update.last_input, &update.controls);
                seen(generation, update.last_message);
                frames.add_cost(update.duration);
                let mut commands = Vec::new();
                for command in update.commands {
                    match command {
                        // Not by way of the session, which can be busy.
                        Command::Playback { seq, command } => {
                            engine.send(command, Some(Applied { generation, seq }));
                        }
                        command => commands.push(command),
                    }
                }
                if !commands.is_empty() {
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
                Command::Playback { seq, command } => {
                    let from = Applied {
                        generation: self.generation,
                        seq: *seq,
                    };
                    self.shared
                        .engine
                        .commands()
                        .send(command.clone(), Some(from));
                }
                Command::Midi { device, data } => {
                    self.shared.inputs.send(*device, data.clone());
                }
                Command::Osc { to, address, args } => {
                    self.shared.inputs.send_osc(to, address, args);
                }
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
