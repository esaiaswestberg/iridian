//! Stores the panel layout per user, as JSON that only the UI interprets.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

use crate::files;

// These commands are synchronous so that Tauri runs them one at a time on the main thread.

#[tauri::command]
pub fn load_layout(app: AppHandle) -> Result<Option<String>, String> {
    files::read(&layout_path(&app)?).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_layout(app: AppHandle, layout: &str) -> Result<(), String> {
    files::write(&layout_path(&app)?, layout).map_err(|e| e.to_string())
}

fn layout_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("layout.json"))
}
