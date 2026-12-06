//! An open project.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use iridian_core::{Frame, ShowGraph, show::Command};
use iridian_engine::{Engine, FrameRate, LoopStats};
use iridian_io_dmx::{Outputs, artnet::Node};
use iridian_project::{Manifest, ManifestError, Watcher};
use iridian_script::{
    LOAD_LIMIT, Loaded, LogLevel, Script, ScriptError, ScriptOptions, TranspileCache,
};

use serde_json::Value;

use crate::{Log, OutputInfo, outputs::OutputManager};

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
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptStatus {
    pub state: ScriptState,
    /// How long the last successful load took.
    pub load_time: Option<Duration>,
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
    Stop,
}

struct Shared {
    project: PathBuf,
    name: String,
    engine: Engine,
    outputs: Mutex<OutputManager>,
    log: Arc<Log>,
    script: Mutex<ScriptStatus>,
}

/// An open project. Closes when dropped.
pub struct Session {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    thread: Option<JoinHandle<()>>,
    /// Nothing if the system does not let us watch.
    _watcher: Option<Watcher>,
}

impl Session {
    /// Opens a project and starts loading its code, now and whenever it changes. The session opens even if that fails later, so
    /// that the code can be fixed.
    pub fn open(project: &Path, log: Arc<Log>) -> Result<Self, OpenError> {
        Self::open_with(project, log, true)
    }

    /// As `open`, but sends nothing until told to if `outputs_enabled` is false.
    pub fn open_with(
        project: &Path,
        log: Arc<Log>,
        outputs_enabled: bool,
    ) -> Result<Self, OpenError> {
        let project = project
            .canonicalize()
            .map_err(|e| OpenError::Folder(project.into(), e))?;
        let manifest = Manifest::load(&project)?;
        let outputs = Arc::new(Outputs::new());
        outputs.set_enabled(outputs_enabled);
        let mut manager = OutputManager::new(outputs.clone());
        manager.apply(&manifest, &project, &log);
        let publish = move |frame| outputs.publish(frame);
        let engine = Engine::start(frame_rate(&manifest), publish).map_err(OpenError::Engine)?;
        let shared = Arc::new(Shared {
            project,
            name: manifest.name,
            engine,
            outputs: Mutex::new(manager),
            log,
            script: Mutex::default(),
        });
        let (messages, rx) = mpsc::channel();
        let controller = Controller {
            shared: shared.clone(),
            messages: messages.clone(),
            cache: TranspileCache::default(),
            generation: 0,
            entry: None,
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

    pub fn script(&self) -> ScriptStatus {
        self.shared.script.lock().unwrap().clone()
    }

    /// The show that is running.
    pub fn show(&self) -> Arc<ShowGraph> {
        self.shared.engine.show()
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

/// Decides which version of the code is running.
struct Controller {
    shared: Arc<Shared>,
    messages: Sender<Message>,
    cache: TranspileCache,
    generation: u64,
    /// The entry point of the latest load. Nothing if the manifest was invalid.
    entry: Option<String>,
    loading: Option<Loading>,
    /// The version of the code that the show is from.
    running: Option<Script>,
}

struct Loading {
    script: Script,
    started: Instant,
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
                Message::Stop => return,
            }
        }
    }

    fn reload(&mut self) {
        // If one is still loading, it is out of date.
        self.loading = None;
        self.generation += 1;
        let generation = self.generation;
        let started = Instant::now();
        let script = match self.start(generation) {
            Ok(script) => script,
            Err(error) => return self.failed(&error),
        };
        self.loading = Some(Loading { script, started });
        self.shared.script.lock().unwrap().state = ScriptState::Loading;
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
        let mut outputs = shared.outputs.lock().unwrap();
        outputs.apply(manifest, &shared.project, &shared.log);
    }

    fn start(&mut self, generation: u64) -> Result<Script, ScriptError> {
        self.entry = None;
        let problem = |message: String| ScriptError {
            message,
            location: None,
            stack: vec![],
        };
        let project = self.shared.project.clone();
        let manifest = Manifest::load(&project).map_err(|e| problem(e.to_string()))?;
        self.apply(&manifest);
        self.entry = Some(manifest.entry.clone());
        let options = ScriptOptions {
            project,
            entry: manifest.entry,
            cache: self.cache.clone(),
            load_limit: LOAD_LIMIT,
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
        let loaded = match result {
            Ok(loaded) => loaded,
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
        let diff = show.changes_since(&self.shared.engine.show()).to_string();
        self.shared.engine.commit(show);
        self.running = Some(loading.script);
        for command in &loaded.declarations.commands {
            match command {
                Command::Blackout { on } => self.shared.engine.set_blackout(*on),
            }
        }

        let load_time = loading.started.elapsed();
        *self.shared.script.lock().unwrap() = ScriptStatus {
            state: ScriptState::Running,
            load_time: Some(load_time),
        };
        let mut message = format!("Loaded in {:.0} ms", load_time.as_secs_f64() * 1e3);
        if !diff.is_empty() {
            message += &format!(": {diff}");
        }
        self.shared.log.write(LogLevel::Info, message);
    }

    fn failed(&self, error: &ScriptError) {
        self.shared.log.script_error(error);
        self.keep_going();
    }

    fn keep_going(&self) {
        let running = match self.running {
            Some(_) => "The last version that worked is still running",
            None => "Nothing is running yet",
        };
        self.shared.log.write(LogLevel::Warn, running);
        self.shared.script.lock().unwrap().state = ScriptState::Failed;
    }
}
