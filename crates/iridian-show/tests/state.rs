//! What outlasts the code and the app. What is sent goes to loopback.

mod common;

use std::{fs, path::PathBuf, time::Duration};

use common::Rig;
use iridian_core::control::ControlValue;
use iridian_script::LogLevel;
use serde_json::{Value, json};

const CODE: &str = "const main = surface('Main')
const fader = main.fader('Fader', { at: [0, 0] })
const toggle = main.button('Toggle', { at: [1, 0], mode: 'toggle' })
const forgetful = main.fader('Forgetful', { at: [2, 0], persist: false, default: 0.2 })
const flash = main.button('Flash', { at: [3, 0] })
a.dimmer.set(() => fader.value + (flash.value ? 0.1 : 0))
b.dimmer.set(() => toggle.value ? 1 : 0)
c.dimmer.set(forgetful)";

fn number(value: f64) -> ControlValue {
    ControlValue::Number(value)
}

fn file(rig: &Rig) -> PathBuf {
    rig.path().join(".iridian/state.json")
}

fn saved(rig: &Rig) -> Option<Value> {
    let text = fs::read_to_string(file(rig)).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

#[test]
fn values_outlast_the_app() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("the defaults", |values| values == [0, 0, 51]);
    // The system may still report that the files were created, and loading them again resets what is
    // not kept.
    rig.watch(Duration::from_secs(1));
    rig.set(&session, "Fader", number(0.4));
    rig.set(&session, "Forgetful", number(1.0));
    rig.press(&session, "Toggle", true);
    rig.press(&session, "Flash", true);
    rig.wait("new values", |values| values == [128, 255, 255]);
    drop(session);
    assert_eq!(
        saved(&rig).unwrap(),
        json!({ "controls": { "Main": { "Fader": 0.4, "Toggle": true } } })
    );

    let session = rig.open();
    rig.wait("the old values", |values| values == [102, 255, 51]);
    assert_eq!(rig.value(&session, "Fader"), Some(number(0.4)));
    assert_eq!(
        rig.value(&session, "Flash"),
        Some(ControlValue::Bool(false))
    );
}

#[test]
fn values_are_saved_soon_but_not_all_the_time() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("output", |values| values == [0, 0, 51]);
    // Nobody has moved anything.
    rig.watch(Duration::from_secs(1));
    assert_eq!(saved(&rig), None);
    let mut versions = 0;
    let mut last = None;
    for i in 0..100 {
        rig.set(&session, "Fader", number(f64::from(i) / 100.0));
        std::thread::sleep(Duration::from_millis(10));
        let now = saved(&rig);
        versions += usize::from(now != last);
        last = now;
    }
    // None, unless the computer is too slow for this test.
    assert!(versions < 5, "{versions}");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(saved(&rig).unwrap()["controls"]["Main"]["Fader"], 0.99);
}

#[test]
fn a_project_can_do_without() {
    let rig = Rig::with_manifest(CODE, r#", "persistState": false"#);
    fs::create_dir(rig.path().join(".iridian")).unwrap();
    let before = r#"{ "controls": { "Main": { "Fader": 1 } } }"#;
    fs::write(file(&rig), before).unwrap();
    let session = rig.open();
    rig.wait("the defaults", |values| values == [0, 0, 51]);
    rig.set(&session, "Fader", number(0.4));
    rig.wait("the new value", |values| values == [102, 0, 51]);
    // That is only about launches.
    rig.save(&CODE.replace("c.dimmer.set(forgetful)", "c.dimmer.set(1)"));
    rig.wait("new code", |values| values == [102, 0, 255]);
    drop(session);
    assert_eq!(fs::read_to_string(file(&rig)).unwrap(), before);
}

#[test]
fn values_that_no_longer_fit_are_changed_or_dropped() {
    let rig = Rig::new(
        "const main = surface('Main')
const shrunk = main.fader('Shrunk', { at: [0, 0], range: [0, 0.2] })
const other = main.button('Other', { at: [1, 0], mode: 'toggle' })
const pick = main.select('Pick', { at: [2, 0], options: ['a', 'b'], default: 'b' })
a.dimmer.set(shrunk)
b.dimmer.set(() => other.value ? 1 : 0.2)
c.dimmer.set(() => pick.value === 'b' ? 1 : 0)",
    );
    fs::create_dir(rig.path().join(".iridian")).unwrap();
    fs::write(
        file(&rig),
        r#"{ "controls": { "Main": { "Shrunk": 0.7, "Other": 0.5, "Pick": "z", "Odd": [1], "Old": 0.1 } } }"#,
    )
    .unwrap();
    let session = rig.open();
    rig.wait("values that fit", |values| values == [51, 51, 255]);
    rig.set(&session, "Shrunk", number(0.1));
    drop(session);
    // That of a control that is gone is kept, as it may come back.
    assert_eq!(
        saved(&rig).unwrap(),
        json!({ "controls": { "Main": { "Shrunk": 0.1, "Old": 0.1 } } })
    );
}

#[test]
fn a_damaged_file_does_no_harm() {
    let rig = Rig::new(CODE);
    fs::create_dir(rig.path().join(".iridian")).unwrap();
    fs::write(file(&rig), "oh no").unwrap();
    let session = rig.open();
    rig.wait("the defaults", |values| values == [0, 0, 51]);
    let warnings = rig.messages(LogLevel::Warn);
    assert!(
        warnings.len() == 1 && warnings[0].contains(".iridian/state.json"),
        "{warnings:?}"
    );
    rig.set(&session, "Fader", number(0.4));
    rig.wait("the new value", |values| values[0] == 102);
    drop(session);
    assert!(saved(&rig).is_some());
}

/// Saves code and waits for it to run. The third value tells.
fn reload(rig: &Rig, marker: u8, code: &str) -> [u8; 2] {
    rig.save(&format!("{code}\nc.dimmer.set({marker} / 255)"));
    rig.wait("new code", |values| values[2] == marker);
    let [a, b, _] = rig.next();
    [a, b]
}

#[test]
fn controls_keep_their_values_when_the_code_changes() {
    let rig = Rig::new(
        "const main = surface('Main')
a.dimmer.set(main.fader('One', { at: [0, 0] }))
b.dimmer.set(main.fader('Two', { at: [1, 0], id: 'second' }))
c.dimmer.set(1)",
    );
    let session = rig.open();
    rig.wait("the defaults", |values| values == [0, 0, 255]);
    rig.set(&session, "One", number(0.2));
    rig.set(&session, "second", number(0.4));
    rig.wait("new values", |values| values == [51, 102, 255]);

    // Elsewhere, in another order, with other variables and other controls in between.
    let values = reload(
        &rig,
        1,
        "const page = surface('Other'), main = surface('Main')
page.fader('One', { at: [0, 0], default: 1 })
const x = main.fader('Two', { at: [5, 5], size: [2, 2], id: 'second', range: [0, 2] })
main.fader('New', { at: [0, 0] })
const y = main.fader('One', { at: [3, 0] })
a.dimmer.set(y); b.dimmer.set(x)",
    );
    assert_eq!(values, [51, 102]);

    // With another label, one is another control. The other has an id.
    let values = reload(
        &rig,
        2,
        "const main = surface('Main')
a.dimmer.set(main.fader('Uno', { at: [0, 0], default: 1 }))
b.dimmer.set(main.fader('Due', { at: [1, 0], id: 'second' }))",
    );
    assert_eq!(values, [255, 102]);

    // Removed.
    let values = reload(&rig, 3, "surface('Main'); a.dimmer.set(0); b.dimmer.set(0)");
    assert_eq!(values, [0, 0]);
    assert_eq!(rig.value(&session, "One"), None);

    // Brought back, but one of them on another surface.
    let values = reload(
        &rig,
        4,
        "const main = surface('Main'), other = surface('Other')
a.dimmer.set(main.fader('One', { at: [0, 0] }))
b.dimmer.set(other.fader('Two', { at: [1, 0], id: 'second', default: 1 }))",
    );
    assert_eq!(values, [51, 255]);

    // Broken code changes nothing, and neither does fixing it.
    rig.set(&session, "One", number(0.6));
    rig.save("surface('Main').fader('One', { at: [0, 0], default: 1 }); throw new Error()");
    rig.wait("an error", |_| !rig.errors().is_empty());
    let values = reload(
        &rig,
        5,
        "a.dimmer.set(surface('Main').fader('One', { at: [0, 0] })); b.dimmer.set(0)",
    );
    assert_eq!(values, [153, 0]);
}

#[test]
fn defaults_apply_to_controls_that_nobody_has_moved() {
    let rig = Rig::new(
        "const main = surface('Main')
a.dimmer.set(main.fader('Moved', { at: [0, 0], default: 0.2 }))
b.dimmer.set(main.fader('Still', { at: [1, 0], default: 0.2 }))
c.dimmer.set(1)",
    );
    let session = rig.open();
    rig.wait("the defaults", |values| values == [51, 51, 255]);
    // Even if that makes no difference.
    rig.set(&session, "Moved", number(0.2));
    let values = reload(
        &rig,
        1,
        "const main = surface('Main')
a.dimmer.set(main.fader('Moved', { at: [0, 0], default: 0.4 }))
b.dimmer.set(main.fader('Still', { at: [1, 0], default: 0.4 }))",
    );
    assert_eq!(values, [51, 102]);
    let values = reload(
        &rig,
        2,
        "const main = surface('Main')
a.dimmer.set(main.fader('Moved', { at: [0, 0], default: 0.6, persist: false }))
b.dimmer.set(0)",
    );
    assert_eq!(values, [153, 0]);
}

#[test]
fn a_code_change_does_not_make_values_flicker() {
    let code = "const main = surface('Main')
a.dimmer.set(main.fader('One', { at: [0, 0] }))
b.dimmer.set(1)";
    let rig = Rig::new(&format!("{code}\nc.dimmer.set(1)"));
    let session = rig.open();
    rig.wait("output", |values| values == [0, 255, 255]);
    rig.set(&session, "One", number(0.2));
    rig.wait("the new value", |values| values == [51, 255, 255]);
    for marker in 1..=5u8 {
        rig.save(&format!("{code}\nc.dimmer.set({marker} / 255)"));
        rig.wait("new code", |values| {
            assert_eq!(values[..2], [51, 255]);
            values[2] == marker
        });
    }
}
