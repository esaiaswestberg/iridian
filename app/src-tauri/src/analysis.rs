//! Analysing the songs of the open project, for the timeline's Analyse button and for AI assistants.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use iridian_core::analysis;
use iridian_project::{Manifest, ProviderCommand};
use iridian_show::analyse::{self, Provider};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{ai::ask, settings::AllowedProvider, state::State};

/// The analyses that run, by the project and the song, to stop them.
#[derive(Default)]
pub struct Analyses(Mutex<HashMap<(PathBuf, String), Arc<AtomicBool>>>);

/// How an analysis is going, for the UI: sent as the event `analysis`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    /// The song, from the project.
    file: String,
    stage: String,
    /// From 0 to 1, if it is known.
    progress: Option<f64>,
    /// Set once it is over, to what became of it: `done`, `failed` or `stopped`.
    outcome: Option<&'static str>,
    /// Why it failed.
    error: Option<String>,
}

/// How often progress is sent to the UI, at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// What is asked for when analysing: the provider by name, or nothing for the project's.
pub fn provider(project: &Path, name: Option<&str>) -> Result<Provider, String> {
    let named = || -> Result<Option<ProviderCommand>, String> {
        let manifest = Manifest::load(project).map_err(|e| e.to_string())?;
        Ok(manifest.analysis.provider)
    };
    match name {
        None => Ok(named()?.map_or(Provider::BuiltIn, Provider::Command)),
        Some("iridian") => Ok(Provider::BuiltIn),
        Some("project") => named()?.map(Provider::Command).ok_or_else(|| {
            "The project names no provider: it would be \"analysis\": { \"provider\": \"...\" } in iridian.json".into()
        }),
        Some(other) => Err(format!(
            "There is no provider '{other}'. Use 'iridian' for Iridian's own analyser, or 'project' for the one that iridian.json names"
        )),
    }
}

/// Analyses a song of the open project and writes its analysis next to it. Asks the user first if
/// there is one already, and before a program of the project's runs for the first time. Returns
/// where it was written, from the project. Blocks until it is done.
pub fn analyse_song(
    app: &AppHandle,
    file: &str,
    provider_name: Option<&str>,
) -> Result<String, String> {
    let state = app.state::<State>();
    let project = {
        let open = state.open.lock().unwrap();
        let open = open.as_ref().ok_or("No project is open")?;
        if open.session.lock().locked {
            return Err(
                "Show Lock is on, so nothing can be analysed. The user can turn it off".into(),
            );
        }
        open.session.project().to_owned()
    };
    analyse::audio_path(&project, file)?;
    let provider = provider(&project, provider_name)?;
    if let Provider::Command(command) = &provider {
        allow(app, &project, command)?;
    }
    let written = analysis::path_for(file);
    if project.join(&written).exists() {
        let message = format!(
            "This replaces {written}, and any corrections that were made to it, with what {} finds.",
            provider.describe()
        );
        if !ask(
            app,
            &format!("Analyse '{file}' again?"),
            &message,
            "Analyse",
            "Cancel",
        ) {
            return Err(format!(
                "The user did not want '{file}' analysed again, so {written} is as it was"
            ));
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let key = (project.clone(), file.to_owned());
    {
        let analyses = app.state::<Analyses>();
        let mut running = analyses.0.lock().unwrap();
        if running.contains_key(&key) {
            return Err(format!("'{file}' is being analysed already"));
        }
        running.insert(key.clone(), cancel.clone());
    }
    let send = |stage: &str, progress: Option<f64>, outcome, error| {
        let _ = app.emit(
            "analysis",
            ProgressEvent {
                file: file.to_owned(),
                stage: stage.to_owned(),
                progress,
                outcome,
                error,
            },
        );
    };
    send("Starting", Some(0.0), None, None);
    let mut last = Instant::now();
    let mut report = |stage: &str, progress: Option<f64>| {
        if last.elapsed() >= PROGRESS_EVERY {
            last = Instant::now();
            send(stage, progress, None, None);
        }
    };
    let result = analyse::analyse(&project, file, &provider, &mut report, &cancel)
        .and_then(|found| analyse::write(&project, file, &found));
    app.state::<Analyses>().0.lock().unwrap().remove(&key);
    match &result {
        Ok(_) => send("Done", Some(1.0), Some("done"), None),
        Err(_) if cancel.load(Ordering::Relaxed) => send("Stopped", None, Some("stopped"), None),
        Err(error) => send("Failed", None, Some("failed"), Some(error.clone())),
    }
    result
}

/// Asks the user before a program that the project names runs for the first time.
fn allow(app: &AppHandle, project: &Path, command: &ProviderCommand) -> Result<(), String> {
    let state = app.state::<State>();
    let allowed = AllowedProvider {
        project: project.to_owned(),
        command: command.describe(),
    };
    if state.settings.get().allowed_providers.contains(&allowed) {
        return Ok(());
    }
    let message = format!(
        "iridian.json names a program to analyse songs with:\n\n{}\n\nIt runs on this Mac, with your permissions. Only allow it if you trust this project.",
        allowed.command
    );
    if !ask(
        app,
        "Run a program of this project?",
        &message,
        "Allow",
        "Don't Allow",
    ) {
        return Err(format!(
            "The user did not allow '{}' to run, so nothing was analysed",
            allowed.command
        ));
    }
    state
        .settings
        .change(|settings| settings.allowed_providers.push(allowed))
}

#[tauri::command(async)]
pub fn analyse_audio(app: AppHandle, file: String) -> Result<String, String> {
    analyse_song(&app, &file, None)
}

/// Stops the analysis of a song of the open project, if one runs.
#[tauri::command]
pub fn stop_analysis(app: AppHandle, file: String) {
    let project = {
        let state = app.state::<State>();
        let open = state.open.lock().unwrap();
        open.as_ref().map(|open| open.session.project().to_owned())
    };
    let Some(project) = project else { return };
    let analyses = app.state::<Analyses>();
    if let Some(cancel) = analyses.0.lock().unwrap().get(&(project, file)) {
        cancel.store(true, Ordering::Relaxed);
    }
}
