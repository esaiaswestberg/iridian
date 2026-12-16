//! Notices when a project's files change.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use notify::{EventKind, RecursiveMode, Watcher as _};

use crate::MANIFEST_FILE;

/// How long files must be left alone before a change is reported, as saving takes several steps and
/// often involves several files.
const DEBOUNCE: Duration = Duration::from_millis(100);
/// A change is reported after this long even if more keep coming.
const MAX_DELAY: Duration = Duration::from_millis(500);

/// Files that changed, relative to the project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    pub paths: BTreeSet<PathBuf>,
}

impl ChangeSet {
    pub fn manifest_changed(&self) -> bool {
        self.paths.contains(Path::new(MANIFEST_FILE))
    }

    /// Whether nothing but the manifest changed.
    pub fn only_manifest(&self) -> bool {
        self.manifest_changed() && self.paths.len() == 1
    }
}

/// Watches `src/`, `fixtures/` and the manifest until dropped.
pub struct Watcher {
    _watcher: notify::RecommendedWatcher,
}

impl Watcher {
    /// Calls `on_change` on a thread of its own.
    pub fn new(
        project: &Path,
        on_change: impl FnMut(ChangeSet) + Send + 'static,
    ) -> notify::Result<Self> {
        // Events contain real paths.
        let root = project.canonicalize()?;
        let (tx, rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            // The other end is gone only while the watcher is being dropped.
            let _ = tx.send(event);
        })?;
        // The whole folder, as those inside it can be created, renamed and deleted.
        watcher.watch(&root, RecursiveMode::Recursive)?;
        std::thread::Builder::new()
            .name("file watcher".into())
            .spawn(move || report(&rx, &root, on_change))?;
        Ok(Self { _watcher: watcher })
    }
}

/// Reports changes once files have been left alone, until there are no more events.
fn report(
    events: &Receiver<notify::Result<notify::Event>>,
    root: &Path,
    mut on_change: impl FnMut(ChangeSet),
) {
    while let Ok(event) = events.recv() {
        let mut changes = ChangeSet::default();
        if !add(&mut changes, root, event) {
            continue;
        }
        let first = Instant::now();
        let mut deadline = first + DEBOUNCE;
        loop {
            match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(event) => {
                    // Unrelated files do not extend the wait.
                    if add(&mut changes, root, event) {
                        deadline = (Instant::now() + DEBOUNCE).min(first + MAX_DELAY);
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return on_change(changes),
            }
        }
        on_change(changes);
    }
}

/// Adds the files of an event that are part of the show. Returns whether there were any.
fn add(changes: &mut ChangeSet, root: &Path, event: notify::Result<notify::Event>) -> bool {
    let paths = match event {
        Ok(event) if event.need_rescan() => {
            // The system lost track, so anything may have changed.
            vec![root.join("src"), root.join(MANIFEST_FILE)]
        }
        Ok(event) if matches!(event.kind, EventKind::Access(_)) => return false,
        Ok(event) => event.paths,
        Err(_) => return false,
    };
    let relevant = paths.iter().filter_map(|path| {
        let path = path.strip_prefix(root).ok()?;
        is_source(path).then(|| path.to_owned())
    });
    let mut any = false;
    for path in relevant {
        any = true;
        changes.paths.insert(path);
    }
    any
}

/// Whether a file, relative to the project, is part of the show: the manifest, code and fixtures,
/// and the analyses of songs, wherever they are.
fn is_source(path: &Path) -> bool {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    let Some(first) = parts.first() else {
        return false;
    };
    // Hidden files include those that editors create while saving, and `.iridian`.
    let ordinary = || {
        parts
            .iter()
            .all(|part| part != "node_modules" && !part.starts_with('.') && !part.ends_with('~'))
    };
    match &**first {
        MANIFEST_FILE => parts.len() == 1,
        "src" | "fixtures" => ordinary(),
        _ => path.to_string_lossy().ends_with(ANALYSIS) && ordinary(),
    }
}

/// How the analysis of a song ends. See `iridian_core::analysis::path_for`.
const ANALYSIS: &str = ".analysis.json";

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Project {
        dir: tempfile::TempDir,
        changes: mpsc::Receiver<ChangeSet>,
        watcher: Watcher,
    }

    fn project() -> Project {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["src", "fixtures", ".iridian", "node_modules/x", "assets"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        // So that the events of creating these are over.
        std::thread::sleep(Duration::from_millis(300));
        let (tx, changes) = mpsc::channel();
        let watcher = Watcher::new(dir.path(), move |c| tx.send(c).unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        while changes.try_recv().is_ok() {}
        Project {
            dir,
            changes,
            watcher,
        }
    }

    impl Project {
        fn write(&self, file: &str) {
            fs::write(self.dir.path().join(file), "x").unwrap();
        }

        /// Everything that changes until it has been quiet for a while.
        fn changes(&self) -> Vec<ChangeSet> {
            let first = self.changes.recv_timeout(Duration::from_secs(5));
            let rest =
                std::iter::from_fn(|| self.changes.recv_timeout(Duration::from_millis(500)).ok());
            first.into_iter().chain(rest).collect()
        }
    }

    fn paths(paths: &[&str]) -> BTreeSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn changes_close_together_are_reported_once() {
        // With made-up events, as the system takes its time delivering real ones.
        let (tx, rx) = mpsc::channel();
        let root = Path::new("/show");
        let files = [
            "src/main.ts",
            "src/rig.ts",
            "fixtures/par.ts",
            "iridian.json",
        ];
        for file in files {
            let event = notify::Event::new(EventKind::Any).add_path(root.join(file));
            tx.send(Ok(event)).unwrap();
        }
        drop(tx);
        let mut changes = Vec::new();
        report(&rx, root, |c| changes.push(c));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert!(changes[0].manifest_changed());
        assert_eq!(changes[0].paths, paths(&files));
    }

    #[test]
    fn saving_by_renaming_and_deleting_are_noticed() {
        let project = project();
        project.write("src/.main.ts.tmp");
        let path = |file| project.dir.path().join(file);
        fs::rename(path("src/.main.ts.tmp"), path("src/main.ts")).unwrap();
        let changes = project.changes();
        assert_eq!(changes[0].paths, paths(&["src/main.ts"]));
        assert!(!changes[0].manifest_changed());
        fs::remove_file(path("src/main.ts")).unwrap();
        assert_eq!(project.changes()[0].paths, paths(&["src/main.ts"]));
    }

    #[test]
    fn other_files_are_ignored() {
        let project = project();
        project.write(".iridian/state.json");
        project.write("node_modules/x/index.js");
        project.write("assets/track.wav");
        project.write("assets/.track.analysis.json.tmp");
        project.write("node_modules/x/song.analysis.json");
        project.write("notes.txt");
        project.write("src/.main.ts.swp");
        std::thread::sleep(Duration::from_millis(400));
        assert!(project.changes.try_recv().is_err());
    }

    #[test]
    fn analyses_of_songs_are_noticed() {
        let project = project();
        project.write("assets/track.analysis.json");
        assert_eq!(
            project.changes()[0].paths,
            paths(&["assets/track.analysis.json"])
        );
        assert!(is_source(Path::new("song.analysis.json")));
        assert!(!is_source(Path::new(".iridian/song.analysis.json")));
    }

    #[test]
    fn a_stream_of_changes_is_not_put_off_for_ever() {
        let project = project();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            project.write("src/main.ts");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(project.changes.try_iter().count() >= 1);
    }

    #[test]
    fn dropping_the_watcher_ends_it() {
        let Project {
            dir,
            changes,
            watcher,
        } = project();
        drop(watcher);
        fs::write(dir.path().join("src/main.ts"), "x").unwrap();
        let result = changes.recv_timeout(Duration::from_secs(2));
        assert_eq!(result, Err(RecvTimeoutError::Disconnected));
    }
}
