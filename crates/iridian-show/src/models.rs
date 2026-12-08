//! The 3D models that are on the stage, and those of fixtures.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::{Duration, SystemTime},
};

use iridian_core::{Location, Problem, ShowGraph, StageKind};
use iridian_import::model::Model;

use crate::Log;

/// How often to find out which are needed, and whether their files have changed.
const INTERVAL: Duration = Duration::from_millis(250);

/// How many warnings about a model there are in the log.
const MOST_WARNINGS: usize = 5;

/// A model that is on the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    /// Its path, as in the code.
    pub file: String,
    /// Whether it is that of fixtures. Such a model is simpler.
    pub fixture: bool,
    pub state: ModelState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelState {
    Loading,
    /// It can be had by this number, which is different once the file has changed.
    Loaded(u64),
    /// Why it cannot be shown.
    Failed(String),
}

/// What decides which models are needed.
pub struct Situation {
    pub show: Arc<ShowGraph>,
    /// How often the code has been loaded from disk.
    pub loads: u64,
    /// Whether Show Lock is on.
    pub locked: bool,
}

/// Loads models in the background, until dropped.
pub struct Models {
    known: Arc<Mutex<BTreeMap<Key, Known>>>,
    /// Ends the thread when it is dropped. It is not waited for, as it can take a while.
    _stop: Sender<()>,
}

/// Its path, and whether it is that of fixtures.
type Key = (String, bool);

struct Known {
    state: ModelState,
    model: Option<Arc<Model>>,
    /// What it was loaded from.
    stamp: Vec<Stamp>,
    /// The other files that it is made of.
    files: Vec<PathBuf>,
    /// What they were like the last time. If one changes, it may not be complete yet.
    seen: Vec<Stamp>,
    /// Which load of the code it has been checked for.
    checked: u64,
}

/// Tells versions of a file apart. Nothing if it does not exist.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

impl Models {
    pub fn start(
        project: PathBuf,
        log: Arc<Log>,
        situation: impl Fn() -> Option<Situation> + Send + 'static,
    ) -> io::Result<Self> {
        let known = Arc::new(Mutex::new(BTreeMap::new()));
        let (stop, stopped) = mpsc::channel::<()>();
        let loader = Loader {
            project,
            log,
            known: known.clone(),
        };
        std::thread::Builder::new()
            .name("models".into())
            .spawn(move || {
                lower_priority();
                while stopped.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                    let Some(situation) = situation() else { return };
                    loader.update(&situation);
                }
            })?;
        Ok(Self { known, _stop: stop })
    }

    pub fn info(&self) -> Vec<ModelInfo> {
        let known = self.known.lock().unwrap();
        let info = known.iter().map(|((file, fixture), known)| ModelInfo {
            file: file.clone(),
            fixture: *fixture,
            state: known.state.clone(),
        });
        info.collect()
    }

    pub fn get(&self, number: u64) -> Option<Arc<Model>> {
        let known = self.known.lock().unwrap();
        let state = ModelState::Loaded(number);
        let found = known.values().find(|known| known.state == state)?;
        found.model.clone()
    }
}

struct Loader {
    project: PathBuf,
    log: Arc<Log>,
    known: Arc<Mutex<BTreeMap<Key, Known>>>,
}

impl Loader {
    fn update(&self, situation: &Situation) {
        let mut wanted = BTreeMap::new();
        for element in &situation.show.stage {
            if let StageKind::Model { file, .. } = &element.kind {
                wanted
                    .entry((file.clone(), false))
                    .or_insert(element.declared_at.clone());
            }
        }
        for fixture in &situation.show.fixtures {
            if let Some(file) = &fixture.definition.physical.model {
                wanted
                    .entry((file.clone(), true))
                    .or_insert(fixture.declared_at.clone());
            }
        }
        let mut known = self.known.lock().unwrap();
        known.retain(|key, _| wanted.contains_key(key));
        for key in wanted.keys() {
            known.entry(key.clone()).or_insert_with(|| Known {
                state: ModelState::Loading,
                model: None,
                stamp: Vec::new(),
                files: Vec::new(),
                seen: Vec::new(),
                checked: 0,
            });
        }
        drop(known);
        for (key, location) in wanted {
            self.check(&key, location, situation);
        }
    }

    /// Loads a model if that has not been done, or if its file has changed.
    fn check(&self, key: &Key, location: Option<Location>, situation: &Situation) {
        let (file, fixture) = key;
        let path = self.project.join(file);
        let stamps = |files: &[PathBuf]| {
            let files = files.iter().map(|file| stamp(file));
            std::iter::once(stamp(&path))
                .chain(files)
                .collect::<Vec<_>>()
        };
        {
            let mut known = self.known.lock().unwrap();
            let Some(known) = known.get_mut(key) else {
                return;
            };
            let now = stamps(&known.files);
            let new = known.state == ModelState::Loading;
            // It stays as it is until changes are applied.
            if !new && situation.locked && known.checked == situation.loads {
                return;
            }
            let settled = std::mem::replace(&mut known.seen, now.clone()) == now || new;
            if !settled {
                return;
            }
            known.checked = situation.loads;
            if !new && known.stamp == now {
                return;
            }
        }
        // Meanwhile, the one from before is still there.
        let before = stamp(&path);
        let result = Model::load(&path).map(|model| match fixture {
            true => model.for_fixture(),
            false => model,
        });
        let mut known = self.known.lock().unwrap();
        let Some(known) = known.get_mut(key) else {
            return;
        };
        known.files = match &result {
            Ok(model) => model.files.clone(),
            Err(_) => Vec::new(),
        };
        known.stamp = stamps(&known.files);
        known.stamp[0] = before;
        known.seen.clone_from(&known.stamp);
        match result {
            Ok(model) => {
                for warning in model.warnings.iter().take(MOST_WARNINGS) {
                    self.log.warning(Problem {
                        message: format!("In the model {file}, {warning}"),
                        location: location.clone(),
                    });
                }
                static NUMBER: AtomicU64 = AtomicU64::new(1);
                known.state = ModelState::Loaded(NUMBER.fetch_add(1, SeqCst));
                known.model = Some(Arc::new(model));
            }
            Err(error) => {
                let message = format!("The model {file} cannot be shown: {error}");
                known.state = ModelState::Failed(error);
                known.model = None;
                self.log.problem(Problem { message, location });
            }
        }
    }
}

/// For threads than which everything else is more important.
pub fn lower_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: It only affects this thread. If it fails, nothing changes.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}
