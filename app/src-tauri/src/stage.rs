//! Stores how the stage is looked at, per project, as JSON that only the UI interprets.

use std::path::{Path, PathBuf};

use tauri::State as Managed;

use crate::{files, state::State};

/// In the project.
const FILE: &str = ".iridian/stage.json";

// These commands are synchronous so that Tauri runs them one at a time on the main thread.

#[tauri::command]
pub fn load_stage(state: Managed<State>, project: PathBuf) -> Result<Option<String>, String> {
    check(&state, &project)?;
    files::read(&project.join(FILE)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_stage(state: Managed<State>, project: PathBuf, stage: &str) -> Result<(), String> {
    check(&state, &project)?;
    files::write(&project.join(FILE), stage).map_err(|e| e.to_string())
}

/// Another project may have been opened since.
fn check(state: &State, project: &Path) -> Result<(), String> {
    let open = state.open.lock().unwrap();
    match open.as_ref().map(|open| open.session.project()) {
        Some(open) if open == project => Ok(()),
        _ => Err("The project is not open".into()),
    }
}
