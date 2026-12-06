//! The projects that were opened most recently.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::files;

const MAX: usize = 10;

/// The newest first.
pub struct Recent {
    file: PathBuf,
    projects: Vec<PathBuf>,
}

impl Recent {
    /// Reads them from a file. If that fails there are none.
    pub fn load(file: PathBuf) -> Self {
        let json = files::read(&file).ok().flatten();
        let projects = json.and_then(|json| serde_json::from_str(&json).ok());
        Self {
            file,
            projects: projects.unwrap_or_default(),
        }
    }

    pub fn projects(&self) -> &[PathBuf] {
        &self.projects
    }

    pub fn add(&mut self, project: &Path) -> io::Result<()> {
        self.projects.retain(|p| p != project);
        self.projects.insert(0, project.into());
        self.projects.truncate(MAX);
        self.save()
    }

    pub fn clear(&mut self) -> io::Result<()> {
        self.projects.clear();
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        files::write(&self.file, &serde_json::to_string_pretty(&self.projects)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_come_first_and_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("recent.json");
        let mut recent = Recent::load(file.clone());
        for i in 0..MAX + 2 {
            recent.add(Path::new(&format!("/{i}"))).unwrap();
        }
        recent.add(Path::new("/5")).unwrap();
        let projects = Recent::load(file.clone()).projects;
        let expected = ["/5", "/11", "/10", "/9", "/8", "/7", "/6", "/4", "/3", "/2"];
        assert_eq!(projects, expected.map(PathBuf::from));

        recent.clear().unwrap();
        assert!(Recent::load(file).projects.is_empty());
    }
}
