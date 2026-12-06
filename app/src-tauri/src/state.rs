//! What the app knows, and telling the UI about it.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use iridian_show::{Log, LogRecord, Session};
use serde::Serialize;
use tauri::{AppHandle, Manager, ipc::Channel};

use crate::{dmx::Watching, outputs::OutputsView, project::Open, recent::Recent};

/// How often the UI is told what has changed.
const INTERVAL: Duration = Duration::from_millis(50);

pub struct State {
    pub log: Arc<Log>,
    pub open: Mutex<Option<Open>>,
    pub recent: Mutex<Recent>,
    /// The universe that the UI is watching.
    pub watching: Mutex<Option<Watching>>,
    /// To the UI, with what it was told last.
    ui: Mutex<Option<Ui>>,
}

struct Ui {
    channel: Channel<Event>,
    last: Option<Snapshot>,
    /// The number of the last log record.
    logged: u64,
}

/// What the UI shows.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    project: Option<ProjectInfo>,
    recent: Vec<PathBuf>,
    outputs: OutputsView,
    /// Those in use.
    universes: Vec<u32>,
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
    Log(Vec<LogRecord>),
}

impl State {
    pub fn new(recent: Recent) -> Self {
        Self {
            log: Arc::new(Log::new()),
            open: Mutex::new(None),
            recent: Mutex::new(recent),
            watching: Mutex::new(None),
            ui: Mutex::new(None),
        }
    }

    fn snapshot(&self) -> Snapshot {
        let open = self.open.lock().unwrap();
        let session = open.as_ref().map(|open| &open.session);
        Snapshot {
            project: session.map(|session| ProjectInfo {
                name: session.name().into(),
                path: session.project().into(),
            }),
            universes: session.map(universes).unwrap_or_default(),
            outputs: session.map(OutputsView::of).unwrap_or_default(),
            recent: self.recent.lock().unwrap().projects().to_vec(),
        }
    }

    fn update_ui(&self) {
        let mut ui = self.ui.lock().unwrap();
        let Some(ui) = &mut *ui else { return };
        let snapshot = self.snapshot();
        if ui.last.as_ref() != Some(&snapshot) {
            let _ = ui.channel.send(Event::State(Box::new(snapshot.clone())));
            ui.last = Some(snapshot);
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
            app.state::<State>().update_ui();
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
        logged: 0,
    });
}
