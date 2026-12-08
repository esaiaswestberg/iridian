//! Reads and writes the files of the project, for the editor.

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use iridian_project::files::{self, Saved};
use serde::Serialize;

use crate::{lock::ProblemView, state::State};

/// No show has nearly as many.
const MAX_FILES: usize = 5000;

#[derive(Debug, PartialEq, Serialize)]
pub struct File {
    /// From the project's folder.
    path: String,
    /// When, in milliseconds since 1970.
    modified: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFiles {
    files: Vec<File>,
    type_errors: Vec<ProblemView>,
}

/// Makes sure that the UI does not mean a project that was open before.
fn check(state: &State, project: &Path) -> Result<(), String> {
    match &*state.open.lock().unwrap() {
        Some(open) if open.session.project() == project => Ok(()),
        _ => Err("The project is not open".into()),
    }
}

/// The files that the editor shows.
#[tauri::command(async)]
pub fn project_files(state: tauri::State<State>, project: PathBuf) -> Result<ProjectFiles, String> {
    check(&state, &project)?;
    let type_errors = match &*state.open.lock().unwrap() {
        Some(open) => open.session.type_errors(),
        None => Vec::new(),
    };
    Ok(ProjectFiles {
        type_errors: type_errors.into_iter().map(Into::into).collect(),
        files: list(&project),
    })
}

#[tauri::command(async)]
pub fn read_file(
    state: tauri::State<State>,
    project: PathBuf,
    file: &str,
) -> Result<String, String> {
    check(&state, &project)?;
    files::read(&project, file).map_err(|error| format!("Could not read {file}: {error}"))
}

/// Saves a file, if nobody changed it since it had the text `before`. Creates it, if there is none.
#[tauri::command(async)]
pub fn write_file(
    state: tauri::State<State>,
    project: PathBuf,
    file: &str,
    before: Option<&str>,
    text: &str,
) -> Result<Saved, String> {
    check(&state, &project)?;
    files::write(&project, file, before.map(str::as_bytes), text.as_bytes())
        .map_err(|error| format!("Could not save {file}: {error}"))
}

/// Files and folders that start with a dot are left out, and so are packages.
fn list(project: &Path) -> Vec<File> {
    let mut files = Vec::new();
    let mut folders = vec![project.to_owned()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            // Links are not followed, as they can go in circles.
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if name.as_encoded_bytes().starts_with(b".") || name == "node_modules" {
                continue;
            }
            if metadata.is_dir() {
                folders.push(entry.path());
            } else if metadata.is_file()
                && let Ok(path) = entry.path().strip_prefix(project)
                && let Some(path) = path.to_str()
            {
                let modified = metadata.modified().ok();
                let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                files.push(File {
                    path: path.into(),
                    modified: modified.map_or(0, |time| time.as_millis() as u64),
                });
            }
        }
        if files.len() > MAX_FILES {
            break;
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let project = root.join("show");
        fs::create_dir_all(project.join("src/deep")).unwrap();
        fs::write(project.join("src/main.ts"), "main").unwrap();
        fs::write(root.join("secret.ts"), "secret").unwrap();
        (dir, project)
    }

    #[test]
    fn hidden_files_and_packages_are_not_listed() {
        let (_dir, project) = project();
        for file in [".git/x", "node_modules/x", "src/deep/b.ts", "iridian.json"] {
            let path = project.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        std::os::unix::fs::symlink(&project, project.join("src/loop")).unwrap();
        let files: Vec<_> = list(&project).into_iter().map(|file| file.path).collect();
        assert_eq!(files, ["iridian.json", "src/deep/b.ts", "src/main.ts"]);
    }
}
