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
