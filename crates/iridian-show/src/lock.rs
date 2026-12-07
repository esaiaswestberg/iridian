//! What Show Lock keeps an eye on: the files that a show is made of.

use std::{collections::BTreeMap, fs, path::Path};

use iridian_core::Problem;
use iridian_project::{LOCAL_FILE, MANIFEST_FILE};

/// The texts of files, by their paths in the project.
pub type Files = BTreeMap<String, String>;

/// A file that is not what it was when the code that is running was loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub file: String,
    /// What is running. Nothing if the file is new.
    pub before: Option<String>,
    /// What is on disk. Nothing if the file was deleted.
    pub after: Option<String>,
}

/// About Show Lock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockStatus {
    pub locked: bool,
    /// The files that have changed since.
    pub pending: Vec<String>,
    /// Whether changes are being checked, to be applied if they are fine.
    pub applying: bool,
    /// Why changes were not applied, the last time that was tried.
    pub problems: Vec<Problem>,
}

/// The files of a project that a change of is noticed.
pub fn read_files(project: &Path) -> Files {
    let mut files = Files::new();
    for name in [MANIFEST_FILE, LOCAL_FILE] {
        read_file(project, &project.join(name), &mut files);
    }
    let mut folders = vec![project.join("src"), project.join("fixtures")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(kind) if kind.is_file() => read_file(project, &path, &mut files),
                _ => {}
            }
        }
    }
    files
}

fn read_file(project: &Path, path: &Path, files: &mut Files) {
    // Others are not code.
    if let Ok(text) = fs::read_to_string(path)
        && let Ok(file) = path.strip_prefix(project)
    {
        files.insert(file.to_string_lossy().into_owned(), text);
    }
}

pub fn changes(before: &Files, after: &Files) -> Vec<FileChange> {
    let mut changes: Vec<_> = before
        .iter()
        .filter(|(file, text)| after.get(*file) != Some(text))
        .map(|(file, text)| FileChange {
            file: file.clone(),
            before: Some(text.clone()),
            after: after.get(file).cloned(),
        })
        .collect();
    let new = after.iter().filter(|(file, _)| !before.contains_key(*file));
    changes.extend(new.map(|(file, text)| FileChange {
        file: file.clone(),
        before: None,
        after: Some(text.clone()),
    }));
    changes.sort_by(|a, b| a.file.cmp(&b.file));
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_found() {
        let files = |files: &[(&str, &str)]| {
            let files = files
                .iter()
                .map(|(file, text)| (file.to_string(), text.to_string()));
            files.collect::<Files>()
        };
        let before = files(&[("a", "1"), ("b", "1"), ("d", "1")]);
        let after = files(&[("a", "1"), ("c", "1"), ("d", "2")]);
        let change = |file: &str, before: Option<&str>, after: Option<&str>| FileChange {
            file: file.into(),
            before: before.map(Into::into),
            after: after.map(Into::into),
        };
        assert_eq!(
            changes(&before, &after),
            [
                change("b", Some("1"), None),
                change("c", None, Some("1")),
                change("d", Some("1"), Some("2")),
            ]
        );
    }
}
