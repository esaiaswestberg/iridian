//! What the app knows, and telling the UI about it.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use arc_swap::ArcSwapOption;
use iridian_core::ShowGraph;
use iridian_show::{Log, LogRecord, PanicControls, Session, TypeChecker};
use serde::Serialize;
use tauri::{AppHandle, Manager, ipc::Channel};

use crate::{
    ai::{Ai, AiView},
    dmx::Watching,
    fixtures::RigView,
    language_server::LanguageServer,
    library::Library,
    lock::LockView,
    menu,
    models::ModelView,
    outputs::OutputsView,
    panic,
    playback::PlaybackView,
    project::Open,
    recent::Recent,
    recovery::{Keeper, Notice},
    scene::SceneView,
    settings::{Settings, Store},
    shortcuts::{Action, Problems},
    status::{EngineView, Meter, ScriptView},
    surfaces,
    timeline::{TimelineView, Waveforms},
    updates::{UpdateView, Updates},
    visual,
};

/// How often the UI is told what has changed.
const INTERVAL: Duration = Duration::from_millis(50);

pub struct State {
    pub log: Arc<Log>,
    pub open: Mutex<Option<Open>>,
    pub recent: Mutex<Recent>,
    pub recovery: Keeper,
    /// Those of the project that is open.
    pub panic: ArcSwapOption<PanicControls>,
    /// Held while opening or closing one.
    pub opening: Mutex<()>,
    pub settings: Store,
    pub updates: Updates,
    /// Whether this build can be updated.
    pub can_update: bool,
    pub shortcut_problems: Problems,
    /// Whether any output may send. Outlives projects, so that opening one does not turn it back on.
    pub outputs_enabled: AtomicBool,
    /// The blackout, output enable and Show Lock that the menu shows.
    menu: Mutex<(bool, bool, bool)>,
    meter: Mutex<Meter>,
    /// The universe that the UI is watching.
    pub watching: Mutex<Option<Watching>>,
    /// To the UI's surfaces.
    pub surfaces: Mutex<Option<surfaces::Watcher>>,
    /// To the UI's visualizer.
    pub visual: Mutex<Option<visual::Watcher>>,
    /// Nothing if the app was built without.
    pub type_checker: Option<TypeChecker>,
    /// For the editor.
    pub language_server: Mutex<Option<LanguageServer>>,
    pub waveforms: Waveforms,
    pub library: Library,
    /// The MCP server, while AI integration is on.
    pub ai: Ai,
    /// To the UI, with what it was told last.
    ui: Mutex<Option<Ui>>,
}

struct Ui {
    channel: Channel<Event>,
    last: Option<Snapshot>,
    playback: Option<PlaybackView>,
    /// What the rig, the scene and the timeline were made from.
    show: Option<Arc<ShowGraph>>,
    models: Vec<ModelView>,
    /// The number of the last log record.
    logged: u64,
}

/// What the UI shows.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    project: Option<ProjectInfo>,
    recent: Vec<PathBuf>,
    engine: Option<EngineView>,
    script: Option<ScriptView>,
    outputs: OutputsView,
    blackout: bool,
    lock: LockView,
    /// Whether any may send.
    outputs_enabled: bool,
    /// About Iridian having ended unexpectedly.
    recovery: Option<Notice>,
    settings: Settings,
    /// Why shortcuts do not work.
    shortcut_problems: Vec<(Action, String)>,
    /// Those in use.
    universes: Vec<u32>,
    update: UpdateView,
    /// Whether this build can be updated.
    can_update: bool,
    ai: AiView,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct ProjectInfo {
    name: String,
    path: PathBuf,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum Event {
    /// Boxed, as it is much larger than the others.
    State(Box<Snapshot>),
    Rig(RigView),
    Scene(SceneView),
    Models(Vec<ModelView>),
    Timeline(TimelineView),
    Playback(PlaybackView),
    Log(Vec<LogRecord>),
}

impl State {
    pub fn new(
        recent: Recent,
        type_checker: Option<TypeChecker>,
        recovery: Keeper,
        settings: Store,
        can_update: bool,
    ) -> Self {
        Self {
            log: Arc::new(Log::new()),
            open: Mutex::new(None),
            recent: Mutex::new(recent),
            recovery,
            panic: ArcSwapOption::empty(),
            opening: Mutex::default(),
            settings,
            updates: Updates::default(),
            can_update,
            shortcut_problems: Problems::default(),
            outputs_enabled: AtomicBool::new(true),
            menu: Mutex::new((false, true, false)),
            meter: Mutex::default(),
            watching: Mutex::new(None),
            surfaces: Mutex::new(None),
            visual: Mutex::new(None),
            type_checker,
            language_server: Mutex::new(None),
            waveforms: Waveforms::default(),
            library: Library::default(),
            ai: Ai::default(),
            ui: Mutex::new(None),
        }
    }

    fn snapshot(&self) -> Snapshot {
        // Before the project, as the server's threads take them the other way round.
        let ai = self.ai.view();
        let mut meter = self.meter.lock().unwrap();
        let open = self.open.lock().unwrap();
        let session = open.as_ref().map(|open| &open.session);
        Snapshot {
            project: session.map(|session| ProjectInfo {
                name: session.name().into(),
                path: session.project().into(),
            }),
            blackout: session.is_some_and(Session::blackout),
            lock: session
                .map(|session| session.lock().into())
                .unwrap_or_default(),
            outputs_enabled: self.outputs_enabled.load(Relaxed),
            universes: session.map(universes).unwrap_or_default(),
            outputs: session.map(OutputsView::of).unwrap_or_default(),
            engine: match session {
                Some(session) => Some(meter.read(session)),
                None => {
                    meter.reset();
                    None
                }
            },
            script: session.map(|session| session.script().into()),
            recent: self.recent.lock().unwrap().projects().to_vec(),
            recovery: self.recovery.notice(),
            settings: self.settings.get(),
            shortcut_problems: self.shortcut_problems.get(),
            update: self.updates.view(),
            can_update: self.can_update,
            ai,
        }
    }

    /// Whether any output may send.
    pub fn outputs_enabled(&self) -> bool {
        self.outputs_enabled.load(Relaxed)
    }

    pub fn blackout(&self) -> bool {
        panic::blackout(self)
    }

    pub fn locked(&self) -> bool {
        let open = self.open.lock().unwrap();
        open.as_ref().is_some_and(|open| open.session.lock().locked)
    }

    /// Whether the menu shows something else than the current state.
    fn menu_is_outdated(&self) -> bool {
        let current = (
            self.blackout(),
            self.outputs_enabled.load(Relaxed),
            self.locked(),
        );
        std::mem::replace(&mut *self.menu.lock().unwrap(), current) != current
    }

    fn update_ui(&self) {
        let mut ui = self.ui.lock().unwrap();
        let Some(ui) = &mut *ui else { return };
        let snapshot = self.snapshot();
        if ui.last.as_ref() != Some(&snapshot) {
            let _ = ui.channel.send(Event::State(Box::new(snapshot.clone())));
            ui.last = Some(snapshot);
        }
        let (show, project) = {
            let open = self.open.lock().unwrap();
            let open = open.as_ref();
            let show = open.map(|open| open.session.show());
            (show, open.map(|open| open.session.project().to_owned()))
        };
        // A new version of the show is another object, as this one is kept.
        if show.as_ref().map(Arc::as_ptr) != ui.show.as_ref().map(Arc::as_ptr) {
            let rig = show.as_deref().map(RigView::from).unwrap_or_default();
            let _ = ui.channel.send(Event::Rig(rig));
            let scene = show.as_deref().map(SceneView::from).unwrap_or_default();
            let _ = ui.channel.send(Event::Scene(scene));
            let timeline = show
                .as_deref()
                .zip(project.as_deref())
                .map(|(show, project)| TimelineView::new(show, project))
                .unwrap_or_default();
            let _ = ui.channel.send(Event::Timeline(timeline));
            ui.show = show;
        }
        let models = {
            let open = self.open.lock().unwrap();
            let models = open.as_ref().map(|open| open.session.models());
            models.unwrap_or_default()
        };
        let models: Vec<_> = models.into_iter().map(ModelView::from).collect();
        if models != ui.models {
            let _ = ui.channel.send(Event::Models(models.clone()));
            ui.models = models;
        }
        // Apart from the rest, as it changes all the time.
        let playback = {
            let open = self.open.lock().unwrap();
            open.as_ref().map(|open| PlaybackView::of(&open.session))
        };
        let playback = playback.unwrap_or_default();
        if ui.playback.as_ref() != Some(&playback) {
            let _ = ui.channel.send(Event::Playback(playback.clone()));
            ui.playback = Some(playback);
        }
        let records = self.log.since(ui.logged);
        if let Some(last) = records.last() {
            ui.logged = last.number;
            let _ = ui.channel.send(Event::Log(records));
        }
    }
}

fn universes(session: &Session) -> Vec<u32> {
    let frame = session.frame();
    frame.universes.iter().map(|u| u.id.get()).collect()
}

/// Keeps the UI up to date for as long as the app runs.
pub fn start_updates(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let state = app.state::<State>();
            state.update_ui();
            // Scripts can change it too.
            if state.menu_is_outdated() {
                menu::update(&app);
            }
            std::thread::sleep(INTERVAL);
        }
    });
}

/// Sends everything, and then what changes, to the UI. Replaces any earlier connection.
#[tauri::command]
pub fn connect(state: tauri::State<State>, channel: Channel<Event>) {
    *state.ui.lock().unwrap() = Some(Ui {
        channel,
        last: None,
        playback: None,
        show: None,
        models: Vec::new(),
        logged: 0,
    });
}
