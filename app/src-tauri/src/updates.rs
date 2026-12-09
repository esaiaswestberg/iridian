//! Updates from GitHub Releases. Looking for them, downloading and installing them all happen on other
//! threads than the engine's and the outputs'. Nothing is installed unless the user clicks, and never
//! while Show Lock is on.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use iridian_script::LogLevel;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::{files, project, state::State};

/// How often to look for one.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// After the first launch, so that it does not compete with opening a project.
const FIRST: Duration = Duration::from_secs(20);

/// What the UI shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum UpdateView {
    #[default]
    None,
    Available {
        version: String,
        notes: Option<String>,
    },
    Downloading {
        /// From 0 to 1, if the size is known.
        progress: Option<f32>,
    },
    Failed {
        version: String,
        message: String,
    },
}

#[derive(Default)]
pub struct Updates {
    update: Mutex<Option<Update>>,
    view: Mutex<UpdateView>,
    /// The version that the user does not want to hear about again.
    dismissed: Mutex<Option<String>>,
}

impl Updates {
    pub fn view(&self) -> UpdateView {
        self.view.lock().unwrap().clone()
    }

    fn set(&self, view: UpdateView) {
        *self.view.lock().unwrap() = view;
    }
}

/// Whether this build can check signatures, and so be updated.
pub fn can_update(app: &AppHandle) -> bool {
    let config = app.config().plugins.0.get("updater");
    let pubkey = config
        .and_then(|c| c.get("pubkey"))
        .and_then(|k| k.as_str());
    pubkey.is_some_and(|key| !key.is_empty())
}

/// Looks for updates now and then, if the user wants that.
pub fn start(app: AppHandle) {
    if !can_update(&app) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            tauri::async_runtime::block_on(check(&app));
            std::thread::sleep(INTERVAL);
        }
    });
}

/// Looks for an update. Being offline, or anything else that goes wrong, only means that there is none.
pub async fn check(app: &AppHandle) {
    let state = app.state::<State>();
    if !state.settings.get().check_updates || !can_update(app) {
        return;
    }
    let busy = matches!(state.updates.view(), UpdateView::Downloading { .. });
    let Ok(updater) = app.updater() else { return };
    let found = match updater.check().await {
        Ok(found) => found,
        Err(error) => {
            state.log.write(
                LogLevel::Debug,
                format!("Could not look for updates: {error}"),
            );
            return;
        }
    };
    let Some(update) = found else { return };
    if busy || state.updates.dismissed.lock().unwrap().as_ref() == Some(&update.version) {
        return;
    }
    state.updates.set(UpdateView::Available {
        version: update.version.clone(),
        notes: update.body.clone(),
    });
    *state.updates.update.lock().unwrap() = Some(update);
}

/// Looks for an update at once, as when the user turns looking for them on.
pub fn check_soon(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { check(&app).await });
}

const LOCKED: &str = "Updates are not installed while Show Lock is on. Turn it off first.";

/// Downloads the update, checks its signature, installs it, and starts the new version with the project
/// that is open.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let state = app.state::<State>();
    if state.locked() {
        return Err(LOCKED.into());
    }
    let Some(update) = state.updates.update.lock().unwrap().take() else {
        return Err("There is no update".into());
    };
    let version = update.version.clone();
    let failed = |message: String| {
        let state = app.state::<State>();
        state.log.write(
            LogLevel::Error,
            format!("Iridian {version} was not installed: {message}"),
        );
        state.updates.set(UpdateView::Failed {
            version: version.clone(),
            message: message.clone(),
        });
        message
    };
    state
        .updates
        .set(UpdateView::Downloading { progress: None });
    let mut received = 0;
    let progress = |chunk: usize, total: Option<u64>| {
        received += chunk;
        let progress = total.map(|total| received as f32 / total.max(1) as f32);
        app.state::<State>()
            .updates
            .set(UpdateView::Downloading { progress });
    };
    let bytes = update
        .download(progress, || {})
        .await
        .map_err(|e| failed(describe(&e)))?;
    // It may have been turned on meanwhile.
    if app.state::<State>().locked() {
        return Err(failed(LOCKED.into()));
    }
    // Checks the signature again, and replaces the app. That takes a moment, and blocks.
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
    match installed {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(failed(describe(&error))),
        Err(error) => return Err(failed(error.to_string())),
    }
    let state = app.state::<State>();
    if state.locked() {
        // Installed, but nothing is restarted.
        state.updates.set(UpdateView::Failed {
            version,
            message: "Installed. It starts the next time Iridian does.".into(),
        });
        return Ok(());
    }
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    if let Some(project) = project::path(&app) {
        remember_project(&folder, &project);
    }
    // Closes the project as quitting does, so that outputs say goodbye.
    app.request_restart();
    Ok(())
}

fn describe(error: &Error) -> String {
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => {
            "It is not signed by Iridian's developers, so it was refused".into()
        }
        Error::Reqwest(_) | Error::Network(_) => format!("It could not be downloaded: {error}"),
        error => error.to_string(),
    }
}

/// Looks for updates, or no longer.
#[tauri::command(async)]
pub fn set_check_updates(app: AppHandle, check: bool) -> Result<(), String> {
    let result = app
        .state::<State>()
        .settings
        .change(|settings| settings.check_updates = check);
    if check {
        check_soon(&app);
    }
    result
}

/// Not about this version again.
#[tauri::command(async)]
pub fn dismiss_update(state: tauri::State<State>) {
    let version = match state.updates.view() {
        UpdateView::Available { version, .. } | UpdateView::Failed { version, .. } => version,
        _ => return,
    };
    *state.updates.dismissed.lock().unwrap() = Some(version);
    state.updates.set(UpdateView::None);
}

const REOPEN: &str = "reopen.json";

fn remember_project(folder: &Path, project: &Path) {
    if let Ok(json) = serde_json::to_string(project) {
        let _ = files::write(&folder.join(REOPEN), &json);
    }
}

/// The project that was open before an update, if the app has just been updated.
pub fn project_to_reopen(folder: &Path) -> Option<PathBuf> {
    let file = folder.join(REOPEN);
    let json = files::read(&file).ok().flatten();
    let _ = std::fs::remove_file(&file);
    serde_json::from_str(&json?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_reopened_once() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(project_to_reopen(dir.path()), None);
        remember_project(dir.path(), Path::new("/shows/club"));
        assert_eq!(
            project_to_reopen(dir.path()),
            Some(PathBuf::from("/shows/club"))
        );
        assert_eq!(project_to_reopen(dir.path()), None);
    }

    #[test]
    fn signatures_that_do_not_match_say_so() {
        let message = describe(&Error::MissingSignedVersion);
        assert!(message.contains("not signed"), "{message}");
    }
}
