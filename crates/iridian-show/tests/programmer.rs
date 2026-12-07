//! What is set by hand. What is sent goes to loopback.

mod common;

use std::time::Duration;

use common::Rig;
use iridian_core::playback::{PlaybackCommand, ProgrammerEdit, ProgrammerPlace};
use iridian_fixtures::{Attribute, AttributeValue};
use iridian_show::Session;

fn set(session: &Session, fixture: &str, value: Option<f32>) {
    let place = ProgrammerPlace {
        fixture: fixture.into(),
        cell: None,
        attribute: Attribute::Dimmer,
    };
    let value = value.map(AttributeValue::Scalar);
    session.play(PlaybackCommand::Program(vec![ProgrammerEdit {
        place,
        value,
    }]));
}

const CODE: &str = "a.dimmer.set(0.8)
b.dimmer.set(0.8, { layer: sdk.layer('top', { priority: 99, blend: 'override' }) })
c.dimmer.set(0.2)
surface('Main').button('Hang', { at: [0, 0] }).onPress(() => Promise.resolve().then(() => { while (true); }))";

#[test]
fn what_is_set_by_hand_wins_until_it_is_cleared() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("the code", |values| values == [204, 204, 51]);
    set(&session, "f1", Some(0.4));
    set(&session, "f2", Some(0.0));
    rig.wait("what is set by hand", |values| values == [102, 0, 51]);
    set(&session, "f1", None);
    rig.wait("what is left", |values| values == [204, 0, 51]);

    // It does not depend on the code.
    rig.save(&format!("{CODE}\nc.dimmer.set(0.4)"));
    rig.wait("the new code", |values| values == [204, 0, 102]);
    session.set_locked(true);
    std::thread::sleep(Duration::from_millis(100));
    assert!(session.lock().locked);
    set(&session, "f3", Some(1.0));
    rig.wait("a change in Show Lock", |values| values == [204, 0, 255]);
    // Nor on whether it works.
    rig.press(&session, "Hang", true);
    set(&session, "f1", Some(1.0));
    rig.wait("a change while it hangs", |values| values == [255, 0, 255]);
    session.play(PlaybackCommand::ClearProgrammer);
    rig.wait("the code", |values| values == [204, 204, 102]);
}

#[test]
fn fixtures_that_come_back_are_still_set() {
    let rig = Rig::new("a.dimmer.set(0.2)");
    let session = rig.open();
    rig.wait("the code", |values| values[0] == 51);
    set(&session, "f1", Some(1.0));
    set(&session, "nobody", Some(1.0));
    rig.wait("what is set by hand", |values| values[0] == 255);
    let file = rig.path().join("src/main.ts");
    let code = std::fs::read_to_string(&file).unwrap();
    rig.save_file("src/main.ts", &code.replace("`f${n}`", "`g${n}`"));
    rig.wait("another fixture", |values| values[0] == 51);
    rig.save_file("src/main.ts", &code);
    rig.wait("the fixture", |values| values[0] == 255);
}

#[test]
fn code_cannot_set_anything_by_hand() {
    for code in [
        "a.dimmer.set(1, { layer: 'programmer' })",
        "sdk.effect('x', { target: a, attributes: {}, layer: 'programmer' })",
        "sdk.cueStack('x', { cues: [], layer: 'programmer' })",
    ] {
        let rig = Rig::new(code);
        let _session = rig.open();
        std::thread::sleep(Duration::from_millis(1000));
        let errors = rig.errors();
        let expected = "The layer 'programmer' is only for what is set by hand";
        assert!(
            errors.len() == 1 && errors[0].ends_with(expected),
            "{errors:?}"
        );
    }
}

const PLAYING: &str = "const main = surface('Main')
a.dimmer.set(0.2)
const wave = sdk.effect('Wave', { target: a, attributes: { dimmer: 1 }, fadeOut: 5 })
const song = sdk.cueStack('Song', { cues: [sdk.cue('A', { follow: 0.1 }, () => b.dimmer.set(1)), sdk.cue('B', () => b.dimmer.set(0.8))] })
const start = main.button('Start', { at: [0, 0] })
start.onPress(() => { wave.start(); song.go() })
main.button('Release', { at: [1, 0] }).onPress(() => sdk.releaseAll(1))
main.button('Wave', { at: [2, 0], mode: 'toggle' }).bind(wave)
main.button('Hang', { at: [3, 0] }).onPress(() => Promise.resolve().then(() => { while (true); }))";

fn start(rig: &Rig, session: &Session) {
    rig.press(session, "Start", true);
    rig.press(session, "Start", false);
    set(session, "f3", Some(1.0));
    rig.wait("everything", |values| values == [255, 204, 255]);
}

#[test]
fn everything_can_be_released_at_once() {
    let rig = Rig::new(PLAYING);
    let session = rig.open();
    rig.wait("the code", |values| values == [51, 0, 0]);
    start(&rig, &session);
    session.set_locked(true);
    session.release_all();
    // All of it in the same frame, however long effects usually take to fade out.
    rig.wait("the release", |values| {
        assert!(
            [[255, 204, 255], [51, 0, 0]].contains(&values),
            "{values:?}"
        );
        values == [51, 0, 0]
    });
    let packets = rig.watch(Duration::from_millis(300));
    assert!(packets.iter().all(|values| *values == [51, 0, 0]));
    rig.wait_for(
        &session,
        "Wave",
        iridian_core::control::ControlValue::Bool(false),
    );

    // Also if the code hangs.
    start(&rig, &session);
    rig.press(&session, "Hang", true);
    std::thread::sleep(Duration::from_millis(50));
    session.release_all();
    rig.wait("the release", |values| values == [51, 0, 0]);
}

#[test]
fn code_can_release_everything() {
    let rig = Rig::new(PLAYING);
    let session = rig.open();
    rig.wait("the code", |values| values == [51, 0, 0]);
    start(&rig, &session);
    rig.press(&session, "Release", true);
    rig.wait("the programmer being cleared", |values| values[2] == 0);
    let packets = rig.watch(Duration::from_millis(1500));
    let halfway = packets
        .iter()
        .filter(|values| (50..150).contains(&values[1]));
    assert!(halfway.count() > 5, "{packets:?}");
    assert_eq!(packets.last(), Some(&[51, 0, 0]));
}
