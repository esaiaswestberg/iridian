//! Reads and writes the files of the project, for the editor.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use iridian_core::Location;
use serde::Serialize;

use crate::state::State;

/// Files that are larger are not code.
const MAX_SIZE: u64 = 2_000_000;
/// No show has nearly as many.
const MAX_FILES: usize = 5000;
/// In the project. Watched by nobody, unlike where the file ends up.
const TEMPORARY: &str = ".iridian/editor.tmp";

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
    type_errors: Vec<TypeError>,
}

#[derive(Serialize)]
pub struct TypeError {
    message: String,
    location: Option<Location>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Saved {
    Saved,
    /// Somebody else has changed the file.
    Conflict,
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
    let type_errors = type_errors.into_iter().map(|problem| TypeError {
        message: problem.message,
        location: problem.location,
    });
    Ok(ProjectFiles {
        type_errors: type_errors.collect(),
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
    read(&project, file).map_err(|error| format!("Could not read {file}: {error}"))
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
    write(&project, file, before, text).map_err(|error| format!("Could not save {file}: {error}"))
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

/// The path of a file, if it is inside the project.
pub fn find(project: &Path, file: &str) -> Option<PathBuf> {
    let path = project.join(file).canonicalize().ok()?;
    (path.starts_with(project) && path.is_file()).then_some(path)
}

fn read(project: &Path, file: &str) -> io::Result<String> {
    let path = find(project, file).ok_or(io::ErrorKind::NotFound)?;
    if fs::metadata(&path)?.len() > MAX_SIZE {
        return Err(io::Error::other("it is too large"));
    }
    fs::read_to_string(path)
}

fn write(project: &Path, file: &str, before: Option<&str>, text: &str) -> io::Result<Saved> {
    let path = match (find(project, file), before) {
        (Some(path), Some(before)) => {
            if fs::read(&path)? != before.as_bytes() {
                return Ok(Saved::Conflict);
            }
            path
        }
        (Some(_), None) => return Ok(Saved::Conflict),
        // Also if it was deleted.
        (None, _) => new_path(project, file)?,
    };
    // Renamed, so that nobody sees a file that is half-written.
    let temporary = project.join(TEMPORARY);
    fs::create_dir_all(temporary.parent().expect("it is in a folder"))?;
    fs::write(&temporary, text)?;
    if let Ok(metadata) = fs::metadata(&path) {
        fs::set_permissions(&temporary, metadata.permissions())?;
    }
    fs::rename(temporary, path)?;
    Ok(Saved::Saved)
}

/// Where to create a file. Its folder is created too.
fn new_path(project: &Path, file: &str) -> io::Result<PathBuf> {
    let valid = file
        .split('/')
        .all(|part| !part.is_empty() && !part.starts_with('.') && part != "node_modules");
    if !valid {
        return Err(io::Error::other("that is not a valid name"));
    }
    let path = project.join(file);
    let folder = path.parent().expect("it is in the project");
    fs::create_dir_all(folder)?;
    // A link may lead elsewhere.
    match folder.canonicalize()?.starts_with(project) && !path.exists() {
        true => Ok(path),
        false => Err(io::Error::other("there is something else")),
    }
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
    fn only_files_of_the_project_are_found() {
        let (_dir, project) = project();
        let expected = Some(project.join("src/main.ts"));
        assert_eq!(find(&project, "src/main.ts"), expected);
        for file in ["src", "src/nope.ts", "../secret.ts", "iridian://sdk", ""] {
            assert_eq!(find(&project, file), None, "{file}");
        }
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

    #[test]
    fn a_file_is_saved_unless_somebody_else_changed_it() {
        let (_dir, project) = project();
        let save = |before, text| write(&project, "src/main.ts", before, text).unwrap();
        assert_eq!(save(Some("main"), "new"), Saved::Saved);
        assert_eq!(save(Some("main"), "newer"), Saved::Conflict);
        assert_eq!(save(None, "newer"), Saved::Conflict);
        assert_eq!(read(&project, "src/main.ts").unwrap(), "new");
    }

    #[test]
    fn files_are_created_only_inside_the_project() {
        let (dir, project) = project();
        let create = |file: &str| write(&project, file, None, "x");
        assert_eq!(create("src/new/a.ts").unwrap(), Saved::Saved);
        assert_eq!(read(&project, "src/new/a.ts").unwrap(), "x");
        std::os::unix::fs::symlink(dir.path(), project.join("out")).unwrap();
        for file in ["../a.ts", "/tmp/a.ts", "out/a.ts", ".git/a.ts", "", "src"] {
            assert!(create(file).is_err(), "{file}");
        }
    }
}
