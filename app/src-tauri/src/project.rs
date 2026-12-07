//! Opening and closing projects.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

use iridian_project::Manifest;
use iridian_script::LogLevel;
use iridian_show::{OpenError, Session, SessionOptions};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::{activity::Activity, menu, state::State};

/// A project while it is open.
pub struct Open {
    /// Not the same for any other, and never 0.
    pub id: u64,
    pub session: Session,
    _activity: Activity,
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
    let app = app.clone();
    // Elsewhere, as it may have to wait for the old one to close.
    std::thread::spawn(move || {
        let state = app.state::<State>();
        match replace(&state, &project) {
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

fn replace(state: &State, project: &Path) -> Result<(), OpenError> {
    let mut open = state.open.lock().unwrap();
    // Most of what can go wrong does so here, while the old one is still open.
    Manifest::load(project)?;
    // Closed first, so that the two never send at the same time.
    *open = None;
    let session = Session::open_with(
        project,
        state.log.clone(),
        SessionOptions {
            outputs_enabled: state.outputs_enabled.load(Relaxed),
            type_checker: state.type_checker.clone(),
            ..Default::default()
        },
    )?;
    let project = session.project();
    let message = format!("Opened {}", project.display());
    state.log.write(LogLevel::Info, message);
    if let Err(error) = state.recent.lock().unwrap().add(project) {
        let message = format!("Could not save the recent projects: {error}");
        state.log.write(LogLevel::Warn, message);
    }
    static LAST_ID: AtomicU64 = AtomicU64::new(0);
    *open = Some(Open {
        id: LAST_ID.fetch_add(1, Relaxed) + 1,
        session,
        _activity: Activity::begin(),
    });
    Ok(())
}

pub fn close(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        app.state::<State>().open.lock().unwrap().take();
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
