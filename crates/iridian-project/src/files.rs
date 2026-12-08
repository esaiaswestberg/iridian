//! Reads and writes the files that make up a project. Paths that lead out of it are not found.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

/// Files that are larger are not code.
const MAX_SIZE: u64 = 2_000_000;
/// In the project. Watched by nobody, unlike where the file ends up.
const TEMPORARY: &str = ".iridian/editor.tmp";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Saved {
    Saved,
    /// Somebody else has changed the file.
    Conflict,
}

/// The path of a file, if it is inside the project.
pub fn find(project: &Path, file: &str) -> Option<PathBuf> {
    let path = project.join(file).canonicalize().ok()?;
    (path.starts_with(project) && path.is_file()).then_some(path)
}

pub fn read(project: &Path, file: &str) -> io::Result<String> {
    let path = find(project, file).ok_or(io::ErrorKind::NotFound)?;
    if fs::metadata(&path)?.len() > MAX_SIZE {
        return Err(io::Error::other("it is too large"));
    }
    fs::read_to_string(path)
}

/// Saves a file, if nobody changed it since it was `before`. Creates it, if there is none.
pub fn write(
    project: &Path,
    file: &str,
    before: Option<&[u8]>,
    content: &[u8],
) -> io::Result<Saved> {
    let path = match (find(project, file), before) {
        (Some(path), Some(before)) => {
            if fs::read(&path)? != before {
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
    fs::write(&temporary, content)?;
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
    fn a_file_is_saved_unless_somebody_else_changed_it() {
        let (_dir, project) = project();
        let save = |before: Option<&str>, text: &str| {
            let before = before.map(str::as_bytes);
            write(&project, "src/main.ts", before, text.as_bytes()).unwrap()
        };
        assert_eq!(save(Some("main"), "new"), Saved::Saved);
        assert_eq!(save(Some("main"), "newer"), Saved::Conflict);
        assert_eq!(save(None, "newer"), Saved::Conflict);
        assert_eq!(read(&project, "src/main.ts").unwrap(), "new");
    }

    #[test]
    fn files_are_created_only_inside_the_project() {
        let (dir, project) = project();
        let create = |file: &str| write(&project, file, None, b"x");
        assert_eq!(create("src/new/a.ts").unwrap(), Saved::Saved);
        assert_eq!(read(&project, "src/new/a.ts").unwrap(), "x");
        std::os::unix::fs::symlink(dir.path(), project.join("out")).unwrap();
        for file in ["../a.ts", "/tmp/a.ts", "out/a.ts", ".git/a.ts", "", "src"] {
            assert!(create(file).is_err(), "{file}");
        }
    }
}
