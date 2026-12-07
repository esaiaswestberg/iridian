//! Show Lock. What is sent goes to loopback.

mod common;

use std::{
    fs,
    time::{Duration, Instant},
};

use common::{Rig, type_checked};
use iridian_core::control::ControlValue;
use iridian_show::{FileChange, LockStatus, ScriptState, Session, SessionOptions};

/// Longer than changes take to be noticed and loaded.
const LONG_ENOUGH: Duration = Duration::from_millis(1500);

fn locked(rig: &Rig, options: SessionOptions) -> Session {
    let session = rig.open_with(options);
    rig.wait("output", |values| values != [0, 0, 0]);
    session.set_locked(true);
    wait(rig, &session, "to be locked", |lock| lock.locked);
    session
}

/// Checks that packets keep coming all the while.
#[track_caller]
fn wait(rig: &Rig, session: &Session, what: &str, condition: impl Fn(&LockStatus) -> bool) {
    let start = Instant::now();
    while !condition(&session.lock()) {
        let lock = session.lock();
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{what}: {lock:?}"
        );
        rig.watch(Duration::from_millis(50));
    }
}

/// Applies changes and returns whether that worked.
#[track_caller]
fn apply(rig: &Rig, session: &Session) -> bool {
    session.apply_changes();
    wait(rig, session, "to start", |lock| {
        lock.applying || lock.pending.is_empty() || !lock.problems.is_empty()
    });
    wait(rig, session, "to finish", |lock| !lock.applying);
    session.lock().problems.is_empty()
}

#[track_caller]
fn messages(session: &Session) -> Vec<String> {
    let problems = session.lock().problems;
    problems.iter().map(ToString::to_string).collect()
}

#[test]
fn changes_wait_until_they_are_applied() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = locked(&rig, type_checked());
    assert_eq!(session.lock().pending, [""; 0]);

    let before = fs::read_to_string(rig.path().join("src/main.ts")).unwrap();
    rig.save("a.dimmer.set(0.2)");
    let after = fs::read_to_string(rig.path().join("src/main.ts")).unwrap();
    wait(&rig, &session, "the change", |lock| {
        lock.pending == ["src/main.ts"]
    });
    let packets = rig.watch(LONG_ENOUGH);
    assert!(packets.iter().all(|values| values[0] == 255));
    assert_eq!(
        session.pending_changes(),
        [FileChange {
            file: "src/main.ts".into(),
            before: Some(before.clone()),
            after: Some(after)
        }]
    );

    assert!(apply(&rig, &session), "{:?}", messages(&session));
    let status = session.lock();
    assert!(status.locked && status.pending.is_empty(), "{status:?}");
    rig.wait("the new code", |values| values[0] == 51);

    // A change that is undone is none.
    rig.save("a.dimmer.set(0.4)");
    wait(&rig, &session, "the change", |lock| {
        !lock.pending.is_empty()
    });
    rig.save("a.dimmer.set(0.2)");
    wait(&rig, &session, "no change", |lock| lock.pending.is_empty());
}

#[test]
fn changes_with_errors_are_not_applied() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = locked(&rig, type_checked());
    let stays = |code: &str, message: &str| {
        rig.save(code);
        wait(&rig, &session, "the change", |lock| {
            lock.problems.is_empty() && !lock.pending.is_empty()
        });
        assert!(!apply(&rig, &session), "{code}");
        let messages = messages(&session);
        assert!(messages[0].contains(message), "{messages:?}");
        assert_eq!(session.lock().pending, ["src/main.ts"]);
        assert_eq!(session.script().state, ScriptState::Running);
        let packets = rig.watch(Duration::from_millis(300));
        assert!(packets.iter().all(|values| *values == [255, 0, 0]));
    };
    stays(
        "a.dimmer.set(0.2); const n: number = 'text'",
        "src/main.ts:3:26: Type 'string'",
    );
    stays(
        "b.dimmer.set(1); throw new Error('oh no')",
        "src/main.ts:3:24: Error: oh no",
    );
    stays("b.dimmer.set(1); while (true) {}", "endless loop");
    stays(
        "fixture(Dimmer, { id: 'x', universe: 1, address: 1 })",
        "overlap",
    );
    // Problems are forgotten once the code is no longer what they are about.
    rig.save("a.dimmer.set(0.2)");
    wait(&rig, &session, "the change", |lock| {
        lock.problems.is_empty()
    });
    assert!(apply(&rig, &session));
    rig.wait("the new code", |values| values[0] == 51);
}

#[test]
fn the_manifest_waits_too() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = locked(&rig, SessionOptions::default());
    let manifest = fs::read_to_string(rig.path().join("iridian.json")).unwrap();
    rig.save_file("iridian.json", r#"{ "name": "Test", "outputs": [] }"#);
    wait(&rig, &session, "the change", |lock| {
        lock.pending == ["iridian.json"]
    });
    rig.watch(LONG_ENOUGH);
    assert_eq!(session.outputs().len(), 1);

    rig.save_file("iridian.json", "{ oh no");
    std::thread::sleep(LONG_ENOUGH);
    assert!(!apply_without_watching(&session));
    assert_eq!(session.outputs().len(), 1);

    let slower = manifest.replacen('{', r#"{ "frameRate": 30,"#, 1);
    rig.save_file("iridian.json", &slower);
    wait(&rig, &session, "the change", |lock| {
        lock.problems.is_empty()
    });
    assert!(apply(&rig, &session), "{:?}", messages(&session));
    assert_eq!(session.lock().pending, [""; 0]);
}

fn apply_without_watching(session: &Session) -> bool {
    session.apply_changes();
    let start = Instant::now();
    while session.lock().applying || session.lock().problems.is_empty() {
        if start.elapsed() > Duration::from_secs(5) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn controls_work_and_keep_their_values() {
    let code = "const main = surface('Main')
a.dimmer.set(main.fader('Fader', { at: [0, 0], default: 1 }))";
    let rig = Rig::new(code);
    let session = locked(&rig, SessionOptions::default());
    rig.set(&session, "Fader", ControlValue::Number(0.4));
    rig.wait("the value", |values| values[0] == 102);
    rig.save(&format!("{code}\nb.dimmer.set(1)"));
    wait(&rig, &session, "the change", |lock| {
        !lock.pending.is_empty()
    });
    assert!(apply(&rig, &session));
    rig.wait("the new code", |values| values == [102, 255, 0]);
}

#[test]
fn turning_it_off_loads_the_changes() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = locked(&rig, SessionOptions::default());
    rig.save("a.dimmer.set(0.2)");
    wait(&rig, &session, "the change", |lock| {
        !lock.pending.is_empty()
    });
    session.set_locked(false);
    rig.wait("the new code", |values| values[0] == 51);
    assert_eq!(session.lock(), LockStatus::default());
    // And those that follow.
    rig.save("a.dimmer.set(0.4)");
    rig.wait("the new code", |values| values[0] == 102);
}

#[test]
fn code_that_stops_is_started_again_as_it_was() {
    let rig = Rig::new(
        "const main = surface('Main')
const full: unknown[] = []
let on = false
main.button('Fill', { at: [0, 0] }).onPress(() => { on = true })
b.dimmer.set(() => { if (on) full.push(new Array(1e6).fill(Math.random())); return 1 })
a.dimmer.set(1)",
    );
    let session = locked(
        &rig,
        SessionOptions {
            restart_after: Duration::ZERO,
            ..SessionOptions::default()
        },
    );
    rig.save("a.dimmer.set(0.2)");
    wait(&rig, &session, "the change", |lock| {
        !lock.pending.is_empty()
    });
    rig.press(&session, "Fill", true);
    let start = Instant::now();
    let restarted = || {
        let messages: Vec<_> = rig.log.since(0).into_iter().map(|r| r.message).collect();
        let start = messages
            .iter()
            .position(|m| m.starts_with("Starting the code that"));
        start.is_some_and(|start| messages[start..].iter().any(|m| m.starts_with("Loaded")))
    };
    while !restarted() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{:?}",
            rig.errors()
        );
        let packets = rig.watch(Duration::from_millis(100));
        assert!(packets.iter().all(|values| values[0] == 255));
    }
    assert_eq!(session.lock().pending, ["src/main.ts"]);
}

#[test]
fn code_that_could_not_be_loaded_is_a_change() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    rig.save("a.dimmer.set(0.2); oh no");
    rig.wait("the error", |_| !rig.errors().is_empty());
    session.set_locked(true);
    wait(&rig, &session, "to be locked", |lock| lock.locked);
    assert_eq!(session.lock().pending, ["src/main.ts"]);
    assert_eq!(session.script().state, ScriptState::Running);
}
