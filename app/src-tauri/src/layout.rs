//! Stores the panel layout per user, as JSON that only the UI interprets.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager};

// These commands are synchronous so that Tauri runs them one at a time on the main thread.

#[tauri::command]
pub fn load_layout(app: AppHandle) -> Result<Option<String>, String> {
    read(&layout_path(&app)?).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_layout(app: AppHandle, layout: &str) -> Result<(), String> {
    write(&layout_path(&app)?, layout).map_err(|e| e.to_string())
}

fn layout_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("layout.json"))
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(layout) => Ok(Some(layout)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Replaces the file by renaming, so a crash cannot leave it half-written.
fn write(path: &Path, layout: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, layout)?;
    fs::rename(temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_layout_reads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(&dir.path().join("layout.json")).unwrap(), None);
    }

    #[test]
    fn saved_layout_replaces_the_previous_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not/created/yet/layout.json");
        write(&path, "first").unwrap();
        write(&path, "second").unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some("second"));
    }
}
