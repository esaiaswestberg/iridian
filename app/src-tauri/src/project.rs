//! Opening and closing projects.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{
            AtomicU64,
            Ordering::{Relaxed, SeqCst},
        },
    },
};

use iridian_project::Manifest;
use iridian_script::LogLevel;
use iridian_show::{OpenError, Session, SessionOptions};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::{activity::Activity, menu, recovery::Saved, shortcuts, state::State};

/// A project while it is open.
pub struct Open {
    /// Not the same for any other, and never 0.
    pub id: u64,
    pub session: Session,
    _activity: Activity,
}

/// The folder of the project that is open.
pub fn path(app: &AppHandle) -> Option<PathBuf> {
    let state = app.state::<State>();
    let open = state.open.lock().unwrap();
    open.as_ref()
        .map(|open| open.session.project().to_path_buf())
}

/// Asks the user for a folder and opens it.
pub fn choose(app: &AppHandle) {
    let dialog = app.dialog().file().set_title("Open Project");
    let app = app.clone();
    dialog.pick_folder(move |folder| {
        if let Some(Ok(folder)) = folder.map(|folder| folder.into_path()) {
            open(&app, folder);
        }
    });
}

/// Opens a project instead of the one that is open. If it cannot be opened, that one stays open.
pub fn open(app: &AppHandle, project: PathBuf) {
    open_from(app, project, None);
}

/// Carries on from where Iridian ended unexpectedly.
pub fn restore(app: &AppHandle, saved: Arc<Saved>) {
    open_from(app, saved.project.clone(), Some(saved));
}

fn open_from(app: &AppHandle, project: PathBuf, saved: Option<Arc<Saved>>) {
    let app = app.clone();
    // Elsewhere, as it may have to wait for the old one to close.
    std::thread::spawn(move || {
        let state = app.state::<State>();
        match replace(&state, &project, saved.as_deref()) {
            Ok(()) => changed(&app),
            Err(error) => {
                let message = error.to_string();
                state.log.write(LogLevel::Error, &message);
                let mut dialog = app
                    .dialog()
                    .message(message)
                    .title(format!("Could not open {}", project.display()))
                    .kind(MessageDialogKind::Error);
                // Without one, it would be somewhere else on the screen.
                if let Some(window) = app.get_webview_window("main") {
                    dialog = dialog.parent(&window);
                }
                dialog.show(|_| {});
            }
        }
    });
}

fn replace(state: &State, project: &Path, saved: Option<&Saved>) -> Result<(), OpenError> {
    // Not `open`, as opening one can take long, and others may be in a hurry.
    let _opening = state.opening.lock().unwrap();
    // Most of what can go wrong does so here, while the old one is still open.
    if saved.is_none_or(|saved| saved.show.code.is_none()) {
        Manifest::load(project)?;
    }
    // Closed first, so that the two never send at the same time.
    take(state);
    static LAST_ID: AtomicU64 = AtomicU64::new(0);
    let id = LAST_ID.fetch_add(1, Relaxed) + 1;
    if let Some(saved) = saved {
        state.outputs_enabled.store(saved.outputs_enabled, Relaxed);
    }
    let path = project.canonicalize();
    let path = path.as_deref().unwrap_or(project);
    let enabled = state.outputs_enabled.load(Relaxed);
    state.recovery.opening(id, path, enabled, saved);
    let session = Session::open_with(
        project,
        state.log.clone(),
        SessionOptions {
            outputs_enabled: state.outputs_enabled.load(Relaxed),
            type_checker: state.type_checker.clone(),
            recovery: saved.map(|saved| Arc::new(saved.show.clone())),
            ..Default::default()
        },
    )
    .inspect_err(|_| state.recovery.closed())?;
    let project = session.project();
    let message = format!("Opened {}", project.display());
    state.log.write(LogLevel::Info, message);
    if let Err(error) = state.recent.lock().unwrap().add(project) {
        let message = format!("Could not save the recent projects: {error}");
        state.log.write(LogLevel::Warn, message);
    }
    let panic = session.panic_controls();
    state.panic.store(Some(Arc::new(panic.clone())));
    // It may have been changed meanwhile.
    panic.set_outputs_enabled(state.outputs_enabled.load(SeqCst));
    *state.open.lock().unwrap() = Some(Open {
        id,
        session,
        _activity: Activity::begin(),
    });
    Ok(())
}

/// Closes the project, if one is open.
fn take(state: &State) {
    let open = state.open.lock().unwrap().take();
    // Until now, it may still be sending.
    drop(open);
    state.panic.store(None);
}

pub fn close(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<State>();
        let opening = state.opening.lock().unwrap();
        take(&state);
        state.recovery.closed();
        drop(opening);
        changed(&app);
    });
}

pub fn clear_recent(app: &AppHandle) {
    let state = app.state::<State>();
    if let Err(error) = state.recent.lock().unwrap().clear() {
        let message = format!("Could not save the recent projects: {error}");
        state.log.write(LogLevel::Warn, message);
    }
    menu::update(app);
}

/// Shows in the menu and the window's title what is open.
fn changed(app: &AppHandle) {
    menu::update(app);
    shortcuts::update(app);
    let state = app.state::<State>();
    let open = state.open.lock().unwrap();
    let title = match &*open {
        Some(open) => open.session.name().to_owned(),
        None => "Iridian".into(),
    };
    drop(open);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_title(&title);
    }
}

#[tauri::command]
pub fn choose_project(app: AppHandle) {
    choose(&app);
}

#[tauri::command]
pub fn open_project(app: AppHandle, path: PathBuf) {
    open(&app, path);
}
