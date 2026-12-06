//! Opens small projects and checks what they output.

use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_core::UniverseId;
use iridian_script::LogLevel;
use iridian_show::{Log, ScriptState, Session};

struct Project {
    dir: tempfile::TempDir,
    log: Arc<Log>,
}

impl Project {
    fn new(main: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let project = Self {
            dir,
            log: Arc::default(),
        };
        project.write("iridian.json", r#"{ "name": "Test" }"#);
        project.save(main);
        project
    }

    fn write(&self, file: &str, content: &str) {
        fs::write(self.dir.path().join(file), content).unwrap();
    }

    fn save(&self, main: &str) {
        self.write("src/main.ts", &code(main));
    }

    fn open(&self) -> Session {
        Session::open(self.dir.path(), self.log.clone()).unwrap()
    }

    /// Errors, as they are shown.
    fn errors(&self) -> Vec<String> {
        let records = self.log.since(0).into_iter();
        let errors = records.filter(|r| r.level == LogLevel::Error);
        errors
            .map(|r| match r.location {
                Some(location) => format!("{location}: {}", r.message),
                None => r.message,
            })
            .collect()
    }
}

fn code(main: &str) -> String {
    format!("import {{ universe }} from '@iridian/sdk'\n{main}")
}

/// The value of a channel of universe 1.
fn channel(session: &Session, number: usize) -> Option<u8> {
    let frame = session.frame();
    let universe = frame.universe(UniverseId::new(1).unwrap())?;
    Some(universe.slots[number - 1])
}

#[track_caller]
fn wait(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(session: &Session, state: ScriptState) {
    wait(&format!("{state:?}"), || session.script().state == state);
}

#[test]
fn a_project_is_loaded_and_output() {
    let project = Project::new("universe(1).channel(1).set(128)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(128));
    wait_for(&session, ScriptState::Running);
    assert!(session.script().load_time.is_some());
    assert_eq!(session.name(), "Test");
    assert_eq!(project.errors(), [""; 0]);
}

#[test]
fn reloading_replaces_the_show() {
    let project = Project::new("universe(1).channel(1).set(1)\nuniverse(1).channel(2).set(2)");
    let session = project.open();
    wait("output", || channel(&session, 2) == Some(2));
    project.save("universe(1).channel(1).set(10)");
    session.reload();
    wait("new output", || channel(&session, 1) == Some(10));
    assert_eq!(channel(&session, 2), Some(0));
}

#[test]
fn a_folder_that_is_not_a_project_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let error = Session::open(dir.path(), Arc::default()).err().unwrap();
    assert!(error.to_string().contains("iridian.json: not found"));
    let error = Session::open(&dir.path().join("nope"), Arc::default()).err();
    assert!(error.unwrap().to_string().contains("nope"));
}
