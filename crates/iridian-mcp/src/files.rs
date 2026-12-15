//! The project's files, as the tools see them: nothing outside the project's folder can be reached.

use std::{
    fs,
    path::{Path, PathBuf},
};

use iridian_project::files::{self, Saved};

/// No show has nearly as many.
const MAX_FILES: usize = 5000;

/// A path from the project's folder, such as `src/main.ts`, checked as far as can be without the
/// disk. Whether it leads out through a link is checked when it is used.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectPath(String);

impl ProjectPath {
    pub fn parse(path: &str) -> Result<Self, String> {
        let path = path.trim().trim_start_matches("./").trim_end_matches('/');
        if path.is_empty() {
            return Err("The path is empty".into());
        }
        if path.starts_with('/') || path.starts_with('~') || path.contains('\\') {
            return Err(format!(
                "{path} is not inside the project. Paths are relative to the project's folder, such as src/main.ts"
            ));
        }
        if path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err(format!(
                "{path} is not inside the project. Paths may not contain `..` or empty parts"
            ));
        }
        Ok(Self(path.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the tools may change it. Hidden folders, such as `.git` and `.iridian`, and packages
    /// are not the project's own code.
    pub fn check_writable(&self) -> Result<(), String> {
        let hidden = self
            .0
            .split('/')
            .any(|part| part.starts_with('.') || part == "node_modules");
        match hidden {
            true => Err(format!(
                "{} cannot be changed: files in hidden folders and in node_modules are not the project's own",
                self.0
            )),
            false => Ok(()),
        }
    }
}

impl std::fmt::Display for ProjectPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A file in a listing.
#[derive(Debug, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    pub size: u64,
}

/// The files in a folder of the project and below, without hidden ones and packages, like the editor.
pub fn list(project: &Path, folder: Option<&ProjectPath>) -> Result<Vec<Listed>, String> {
    let start = match folder {
        None => project.to_owned(),
        Some(folder) => {
            let path = project.join(folder.as_str());
            let real = path
                .canonicalize()
                .map_err(|_| format!("There is no folder {folder}"))?;
            if !real.starts_with(project) || !real.is_dir() {
                return Err(format!("There is no folder {folder} in the project"));
            }
            real
        }
    };
    let mut found = Vec::new();
    let mut folders = vec![start];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            // Links are not followed, as they can go in circles or out of the project.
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
                found.push(Listed {
                    path: path.into(),
                    size: metadata.len(),
                });
            }
        }
        if found.len() > MAX_FILES {
            break;
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// The text of a file, if it is in the project.
pub fn read(project: &Path, file: &ProjectPath) -> Result<Option<String>, String> {
    match files::find(project, file.as_str()) {
        None if exists(project, file) => Err(format!("{file} is not inside the project")),
        None => Ok(None),
        Some(_) => files::read(project, file.as_str())
            .map(Some)
            .map_err(|e| format!("Could not read {file}: {e}")),
    }
}

/// Whether there is something at the path, even if it leads out of the project.
fn exists(project: &Path, file: &ProjectPath) -> bool {
    fs::symlink_metadata(project.join(file.as_str())).is_ok()
}

/// Writes a file, if it is still `before`, or creates it if `before` is nothing.
pub fn write(
    project: &Path,
    file: &ProjectPath,
    before: Option<&str>,
    text: &str,
) -> Result<(), String> {
    file.check_writable()?;
    if before.is_none() && exists(project, file) && files::find(project, file.as_str()).is_none() {
        return Err(format!("{file} is not a file inside the project"));
    }
    match files::write(
        project,
        file.as_str(),
        before.map(str::as_bytes),
        text.as_bytes(),
    ) {
        Ok(Saved::Saved) => Ok(()),
        Ok(Saved::Conflict) => Err(format!(
            "{file} was changed by someone else meanwhile. Read it again, and make the change to what it is now"
        )),
        Err(e) => Err(format!("Could not write {file}: {e}")),
    }
}

/// Deletes a file of the project.
pub fn delete(project: &Path, file: &ProjectPath) -> Result<(), String> {
    file.check_writable()?;
    let path = found(project, file)?;
    fs::remove_file(path).map_err(|e| format!("Could not delete {file}: {e}"))
}

/// Where a file of the project is.
pub fn found(project: &Path, file: &ProjectPath) -> Result<PathBuf, String> {
    match files::find(project, file.as_str()) {
        Some(path) => Ok(path),
        None if exists(project, file) => Err(format!("{file} is not a file inside the project")),
        None => Err(format!("There is no file {file}")),
    }
}

/// Lines of a text, numbered from 1, from `offset` for at most `limit`.
pub fn numbered(text: &str, offset: usize, limit: usize) -> (String, usize, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let start = offset.max(1).min(lines.len().max(1));
    let end = (start - 1 + limit).min(lines.len());
    let width = end.max(1).to_string().len();
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate().take(end).skip(start - 1) {
        out.push_str(&format!("{:>width$}\t{line}\n", i + 1));
    }
    (out, start, lines.len())
}

/// Replaces `old` by `new`, which must be there exactly once unless `all`.
pub fn replace(text: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
    if old.is_empty() {
        return Err("old_text is empty".into());
    }
    match text.matches(old).count() {
        0 => Err("old_text is not in the file. Read the file again, and copy the text exactly, without line numbers".into()),
        1 => Ok(text.replacen(old, new, 1)),
        _ if all => Ok(text.replace(old, new)),
        n => Err(format!(
            "old_text is in the file {n} times. Add more of the text around it so that it is there once, or set replace_all"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let project = root.join("show");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/main.ts"), "main").unwrap();
        fs::write(root.join("secret.ts"), "secret").unwrap();
        (dir, project)
    }

    fn path(text: &str) -> ProjectPath {
        ProjectPath::parse(text).unwrap()
    }

    #[test]
    fn paths_that_lead_out_are_refused() {
        for bad in [
            "",
            "/etc/passwd",
            "~/x",
            "../secret.ts",
            "src/../../secret.ts",
            "src//a",
            "a\\b",
        ] {
            assert!(ProjectPath::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(path("./src/main.ts").as_str(), "src/main.ts");
        assert_eq!(path("src/").as_str(), "src");
    }

    #[test]
    fn links_out_of_the_project_are_refused() {
        let (_dir, project) = project();
        let outside = project.parent().unwrap();
        std::os::unix::fs::symlink(outside.join("secret.ts"), project.join("src/link.ts")).unwrap();
        std::os::unix::fs::symlink(outside, project.join("src/out")).unwrap();
        assert!(read(&project, &path("src/link.ts")).is_err());
        assert!(read(&project, &path("src/out/secret.ts")).is_err());
        assert!(write(&project, &path("src/link.ts"), None, "x").is_err());
        assert!(write(&project, &path("src/out/new.ts"), None, "x").is_err());
        assert!(delete(&project, &path("src/link.ts")).is_err());
        assert!(list(&project, Some(&path("src/out"))).is_err());
        assert_eq!(
            fs::read_to_string(outside.join("secret.ts")).unwrap(),
            "secret"
        );
        assert!(!outside.join("new.ts").exists());
    }

    #[test]
    fn hidden_folders_and_packages_can_be_read_but_not_changed() {
        let (_dir, project) = project();
        fs::create_dir_all(project.join(".iridian/types")).unwrap();
        fs::write(project.join(".iridian/types/a.d.ts"), "types").unwrap();
        let types = path(".iridian/types/a.d.ts");
        assert_eq!(read(&project, &types).unwrap().as_deref(), Some("types"));
        assert!(write(&project, &types, Some("types"), "x").is_err());
        assert!(write(&project, &path(".git/config"), None, "x").is_err());
        assert!(write(&project, &path("node_modules/x/index.js"), None, "x").is_err());
        assert!(delete(&project, &types).is_err());
    }

    #[test]
    fn files_are_written_unless_changed_meanwhile() {
        let (_dir, project) = project();
        let main = path("src/main.ts");
        write(&project, &main, Some("main"), "new").unwrap();
        assert!(write(&project, &main, Some("main"), "newer").is_err());
        assert!(write(&project, &main, None, "newer").is_err());
        write(&project, &path("src/deep/new.ts"), None, "created").unwrap();
        assert_eq!(
            read(&project, &path("src/deep/new.ts")).unwrap().as_deref(),
            Some("created")
        );
        assert_eq!(read(&project, &path("src/none.ts")).unwrap(), None);
        delete(&project, &main).unwrap();
        assert_eq!(read(&project, &main).unwrap(), None);
    }

    #[test]
    fn listings_leave_out_hidden_files_and_packages() {
        let (_dir, project) = project();
        for file in [".git/x", "node_modules/x", "iridian.json"] {
            let path = project.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "{}").unwrap();
        }
        let all: Vec<_> = list(&project, None)
            .unwrap()
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(all, ["iridian.json", "src/main.ts"]);
        let src: Vec<_> = list(&project, Some(&path("src")))
            .unwrap()
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(src, ["src/main.ts"]);
    }

    #[test]
    fn lines_are_numbered() {
        assert_eq!(numbered("a\nb\nc", 2, 1), ("2\tb\n".into(), 2, 3));
        assert_eq!(numbered("a\nb", 1, 10).0, "1\ta\n2\tb\n");
        assert_eq!(numbered("", 1, 10), (String::new(), 1, 0));
    }

    #[test]
    fn text_is_replaced_once_unless_all() {
        assert_eq!(replace("a b a", "b", "c", false).unwrap(), "a c a");
        assert!(replace("a b a", "a", "c", false).is_err());
        assert_eq!(replace("a b a", "a", "c", true).unwrap(), "c b c");
        assert!(replace("a", "x", "c", false).is_err());
    }
}
