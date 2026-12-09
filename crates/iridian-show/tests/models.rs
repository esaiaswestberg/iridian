//! 3D models on the stage. What is sent goes to loopback.

mod common;

use std::{
    fmt::Write,
    time::{Duration, Instant},
};

use common::Rig;
use iridian_show::{ModelState, Session, SessionOptions};

const TRIANGLE: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
const TWO: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\nf 3 2 1\n";
const CODE: &str = "import { model } from '@iridian-dmx/sdk/stage'
model('venue.obj', { scale: 0.5, up: 'z' })
a.dimmer.set(1)";

/// Longer than changes take to be noticed and loaded.
const LONG_ENOUGH: Duration = Duration::from_millis(2000);

#[track_caller]
fn wait(rig: &Rig, session: &Session, what: &str, condition: impl Fn(&ModelState) -> bool) {
    let start = Instant::now();
    loop {
        let models = session.models();
        if models.iter().any(|model| condition(&model.state)) {
            return;
        }
        let late = start.elapsed() > Duration::from_secs(30);
        assert!(!late, "{what}: {models:?}, {:?}", rig.errors());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for the model to have so many triangles. Returns its number.
#[track_caller]
fn loaded(rig: &Rig, session: &Session, triangles: usize) -> u64 {
    let number = |state: &ModelState| match state {
        ModelState::Loaded(number) => Some(*number),
        _ => None,
    };
    let size = |number| session.model(number).map(|model| model.indices.len() / 3);
    wait(rig, session, "the model", |state| {
        number(state).and_then(size) == Some(triangles)
    });
    number(&session.models()[0].state).unwrap()
}

fn lit(rig: &Rig) {
    rig.wait("output", |values| values[0] == 255);
}

#[test]
fn models_are_loaded_again_only_if_they_have_changed() {
    let rig = Rig::new(CODE);
    rig.save_file("venue.obj", TRIANGLE);
    let session = rig.open();
    let first = loaded(&rig, &session, 1);

    rig.save(&CODE.replace("set(1)", "set(0.2)"));
    rig.wait("the new code", |values| values[0] == 51);
    std::thread::sleep(LONG_ENOUGH);
    assert_eq!(loaded(&rig, &session, 1), first);

    rig.save_file("venue.obj", TWO);
    assert_ne!(loaded(&rig, &session, 2), first);
    assert!(session.model(first).is_none());

    rig.save("a.dimmer.set(1)");
    lit(&rig);
    let start = Instant::now();
    while !session.models().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(rig.errors(), [""; 0]);
}

#[test]
fn the_show_goes_on_without_a_model() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    lit(&rig);
    let missing = ModelState::Failed("there is no file venue.obj".into());
    wait(&rig, &session, "an error", |state| *state == missing);
    let errors = rig.errors();
    assert!(
        errors.iter().any(|error| error
            .contains("The model venue.obj cannot be shown: there is no file venue.obj")),
        "{errors:?}"
    );
    let log = rig.log.since(0);
    let location = log.iter().find_map(|record| {
        let is_it = record.message.starts_with("The model");
        record.location.clone().filter(|_| is_it)
    });
    assert_eq!(location.unwrap().line, 4);

    rig.save_file("venue.obj", TRIANGLE);
    loaded(&rig, &session, 1);
    rig.save_file("venue.obj", "v nonsense");
    wait(
        &rig,
        &session,
        "another error",
        |state| matches!(state, ModelState::Failed(error) if error.contains("not a valid OBJ file")),
    );
    lit(&rig);
}

#[test]
fn models_are_loaded_again_if_their_materials_change() {
    let rig = Rig::new(CODE);
    let obj = "mtllib venue.mtl\nusemtl wall\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nf 1/1 2/1 3/1\n";
    rig.save_file("venue.mtl", "newmtl wall\nmap_Kd wall.png\n");
    rig.save_file("venue.obj", obj);
    let session = rig.open();
    let first = loaded(&rig, &session, 1);
    let warnings = || {
        let log = rig.log.since(0);
        let wall = log.iter().filter(|r| r.message.contains("wall.png"));
        wall.map(|r| r.message.clone()).collect::<Vec<_>>()
    };
    let expected =
        "In the model venue.obj, the image wall.png cannot be shown: there is no file wall.png";
    assert_eq!(warnings(), [expected]);
    std::thread::sleep(LONG_ENOUGH);
    assert_eq!(loaded(&rig, &session, 1), first);

    let other =
        |number| move |state: &ModelState| matches!(state, ModelState::Loaded(n) if *n != number);
    rig.save_file("wall.png", "nonsense");
    wait(&rig, &session, "another version", other(first));
    let second = loaded(&rig, &session, 1);
    let last =
        "In the model venue.obj, the image wall.png cannot be shown: it is neither PNG nor JPEG";
    assert_eq!(warnings(), [expected, last]);
    rig.save_file("venue.mtl", "newmtl wall\nKd 1 0 0\n");
    wait(&rig, &session, "without it", other(second));
    lit(&rig);
}

#[test]
fn show_lock_keeps_models_as_they_are() {
    let rig = Rig::new(CODE);
    rig.save_file("venue.obj", TRIANGLE);
    let session = rig.open_with(SessionOptions::default());
    let first = loaded(&rig, &session, 1);
    session.set_locked(true);
    let start = Instant::now();
    while !session.lock().locked {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }

    rig.save_file("venue.obj", TWO);
    std::thread::sleep(LONG_ENOUGH);
    assert_eq!(loaded(&rig, &session, 1), first);

    session.apply_changes();
    loaded(&rig, &session, 2);
}

#[test]
fn a_large_model_does_not_delay_the_output() {
    let rig = Rig::new(CODE);
    let mut obj = String::new();
    for i in 0..300_000 {
        writeln!(obj, "v {i}.125 0.25 1.5\nv {i} 1 0\nv {i} 0 1\nf -1 -2 -3").unwrap();
    }
    rig.save_file("venue.obj", &obj);
    let session = rig.open();
    lit(&rig);
    let start = Instant::now();
    let is_loading = || {
        session
            .models()
            .iter()
            .all(|m| m.state == ModelState::Loading)
    };
    while is_loading() {
        assert!(start.elapsed() < Duration::from_secs(60));
        rig.watch(Duration::from_millis(100));
    }
    loaded(&rig, &session, 300_000);
    assert_eq!(session.engine_stats().skipped, 0);
}

#[test]
fn fixtures_can_have_models() {
    let rig = Rig::new(
        "import { defineFixture, fixture } from '@iridian-dmx/sdk'
const Own = defineFixture({
  name: 'Own', manufacturer: 'Test', shape: 'par', physical: { model: './own.obj' },
  modes: { '1ch': [{ name: 'Dimmer', attribute: 'dimmer' }] },
})
fixture(Own, { id: 'own1', patch: '1.101' })
fixture(Own, { id: 'own2', patch: '1.102' })
a.dimmer.set(1)",
    );
    rig.save_file("src/own.obj", TWO);
    let session = rig.open();
    let first = loaded(&rig, &session, 2);
    let models = session.models();
    assert_eq!(models.len(), 1);
    assert_eq!((&*models[0].file, models[0].fixture), ("src/own.obj", true));

    // As with other models, it stays as it is in Show Lock.
    session.set_locked(true);
    let start = Instant::now();
    while !session.lock().locked {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    rig.save_file("src/own.obj", TRIANGLE);
    std::thread::sleep(LONG_ENOUGH);
    assert_eq!(loaded(&rig, &session, 2), first);
    session.apply_changes();
    loaded(&rig, &session, 1);
}
