//! Carrying on after Iridian has ended unexpectedly. What is sent goes to loopback.

mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use common::Rig;
use iridian_core::{
    control::ControlValue,
    playback::{PlaybackCommand, ProgrammerEdit, ProgrammerPlace},
};
use iridian_fixtures::{Attribute, AttributeValue};
use iridian_show::{Recovery, Session, SessionOptions};

/// Two cues, the first of which starts an effect, and a fader.
const SHOW: &str = "
const glow = sdk.effect('Glow', { target: c, attributes: { dimmer: 0.6 } })
sdk.cueStack('Song', { cues: [
  sdk.cue('one', () => { glow.start(); a.dimmer.set(0.2) }),
  sdk.cue('two', { fade: 100 }, () => { a.dimmer.set(0.4) }),
] })
const fader = surface('Main').fader('Level', { at: [0, 0] })
b.dimmer.set(fader)
sdk.tempo.bpm = 90
";

#[track_caller]
fn until(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What is left if Iridian ends now, after having been saved and read.
fn crash(session: Session) -> Arc<Recovery> {
    let recovery = session.recovery();
    drop(session);
    let json = serde_json::to_string(&recovery).unwrap();
    let mut read: Recovery = serde_json::from_str(&json).unwrap();
    read.code = recovery.code.map(|code| {
        let json = serde_json::to_string(&*code).unwrap();
        Arc::new(serde_json::from_str(&json).unwrap())
    });
    Arc::new(read)
}

fn recover(rig: &Rig, recovery: Arc<Recovery>) -> Session {
    rig.drain();
    rig.open_with(SessionOptions {
        recovery: Some(recovery),
        ..Default::default()
    })
}

fn program(value: f32) -> PlaybackCommand {
    PlaybackCommand::Program(vec![ProgrammerEdit {
        place: ProgrammerPlace {
            fixture: "f3".into(),
            cell: None,
            attribute: Attribute::Dimmer,
        },
        value: Some(AttributeValue::Scalar(value)),
    }])
}

#[test]
fn the_show_is_as_it_was() {
    let rig = Rig::with_manifest(SHOW, r#", "persistState": false"#);
    let session = rig.open();
    until("the control", || rig.value(&session, "Level").is_some());
    rig.set(&session, "Level", ControlValue::Number(0.8));
    for cue in ["one", "two"] {
        session.play(PlaybackCommand::GoTo {
            stack: "Song".into(),
            cue: cue.into(),
            initial: false,
        });
    }
    until("the tempo", || session.playback().declared_bpm.is_some());
    session.play(PlaybackCommand::Bpm { bpm: 133.0 });
    session.play(PlaybackCommand::StopEffect {
        name: "Glow".into(),
        fade: None,
    });
    session.play(program(0.4));
    rig.wait("the show", |values| values[1..] == [204, 102]);

    let session = recover(&rig, crash(session));
    // At once, although the cue takes a long time.
    rig.wait("the show", |values| values == [102, 204, 102]);
    let moment = session.playback();
    assert_eq!(moment.bpm, 133.0);
    assert!(!moment.playback.effects[0].running, "it was stopped");
    // It goes on from there.
    session.play(PlaybackCommand::ReleaseAll { fade: 0.0 });
    rig.wait("nothing but the fader", |values| values == [0, 204, 0]);
}

#[test]
fn blackout_lasts() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    session.set_blackout(true);
    let session = recover(&rig, crash(session));
    until("the code", || session.script().load_time.is_some());
    let packets = rig.watch(Duration::from_millis(500));
    assert!(packets.iter().all(|values| *values == [0; 3]));
    session.set_blackout(false);
    rig.wait("output", |values| values[0] == 255);
}

#[test]
fn show_lock_stays_on_with_the_code_that_was_running() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    session.set_locked(true);
    until("to be locked", || session.lock().locked);
    rig.save("a.dimmer.set(0.2)");
    rig.save_file("iridian.json", "not even JSON");
    until("the changes", || session.lock().pending.len() == 2);

    // It may well happen more than once.
    let mut session = recover(&rig, crash(session));
    for _ in 0..2 {
        rig.wait("output", |values| values != [0; 3]);
        let packets = rig.watch(Duration::from_secs(1));
        assert!(packets.iter().all(|values| values[0] == 255));
        assert!(session.lock().locked);
        assert_eq!(session.lock().pending, ["iridian.json", "src/main.ts"]);
        session = recover(&rig, crash(session));
    }
    rig.save_manifest("");
    until("one change", || session.lock().pending == ["src/main.ts"]);
    session.apply_changes();
    rig.wait("the new code", |values| values[0] == 51);

    // What was applied is what was running.
    rig.save("a.dimmer.set(0.4)");
    let session = recover(&rig, crash(session));
    rig.wait("output", |values| values[0] == 51);
    session.set_locked(false);
    rig.wait("what is on disk", |values| values[0] == 102);
}

#[test]
fn without_what_was_running_show_lock_is_still_on() {
    let rig = Rig::new("a.dimmer.set(1)");
    let recovery = Recovery {
        locked: true,
        ..Default::default()
    };
    let session = recover(&rig, Arc::new(recovery));
    rig.wait("output", |values| values[0] == 255);
    until("to be locked", || session.lock().locked);
}

#[test]
fn what_was_running_may_no_longer_work() {
    let rig = Rig::new("throw new Error('no')");
    let session = rig.open();
    until("the error", || !rig.errors().is_empty());
    drop(session);
    rig.save("a.dimmer.set(1)");
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    session.set_locked(true);
    until("to be locked", || session.lock().locked);
    let saved = crash(session);
    let mut json = serde_json::to_value(saved.code.as_deref().unwrap()).unwrap();
    let text = json.to_string().replace("a.dimmer.set(1)", "a.gone()");
    json = serde_json::from_str(&text).unwrap();
    let recovery = Recovery {
        code: Some(Arc::new(serde_json::from_value(json).unwrap())),
        ..Recovery::clone(&saved)
    };
    let session = recover(&rig, Arc::new(recovery));
    rig.wait("what is on disk", |values| values[0] == 255);
    until("to be locked", || session.lock().locked);
}
