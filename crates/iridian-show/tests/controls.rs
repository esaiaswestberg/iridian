//! Controls in a running show. What is sent goes to loopback.

mod common;

use std::time::Duration;

use common::Rig;
use iridian_core::control::ControlValue;
use iridian_show::{ScriptState, SessionOptions};

#[test]
fn a_fader_drives_a_fixture() {
    let rig = Rig::new(
        "const main = surface('Main')
const master = main.fader('Master', { at: [0, 0], default: 0.2 })
const other = main.fader('Other', { at: [1, 0] })
a.dimmer.set(master)
b.dimmer.set(() => other.value)
master.onChange((v) => { other.value = v / 2 })",
    );
    let session = rig.open();
    rig.wait("the default", |values| values[..2] == [51, 0]);
    rig.set(&session, "Master", ControlValue::Number(0.8));
    rig.wait("the new value", |values| values[..2] == [204, 102]);
    // Beyond its range.
    rig.set(&session, "Master", ControlValue::Number(7.0));
    rig.wait("the highest value", |values| values[..2] == [255, 128]);
    assert_eq!(
        rig.value(&session, "Other"),
        Some(ControlValue::Number(0.5))
    );
    // There is no such control.
    rig.set(&session, "Nope", ControlValue::Number(1.0));
    assert_eq!(rig.value(&session, "Nope"), None);
}

#[test]
fn the_last_one_to_move_a_control_wins() {
    let rig = Rig::new(
        "const main = surface('Main')
const fader = main.fader('Fader', { at: [0, 0] })
a.dimmer.set(() => { if (fader.value > 0.5) fader.value = 0.5; return fader.value })",
    );
    let session = rig.open();
    rig.wait("output", |values| values[0] == 0);
    // The code has the last word, however often it is moved.
    for i in 0..200 {
        let value = f64::from(i % 10) / 10.0;
        rig.set(&session, "Fader", ControlValue::Number(value));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rig.wait_for(&session, "Fader", ControlValue::Number(0.5));
    rig.set(&session, "Fader", ControlValue::Number(0.2));
    rig.wait("the new value", |values| values[0] == 51);
    rig.watch(std::time::Duration::from_millis(500));
    assert_eq!(
        rig.value(&session, "Fader"),
        Some(ControlValue::Number(0.2))
    );
}

#[test]
fn surfaces_that_make_no_sense_do_not_load() {
    let rig = Rig::new("a.dimmer.set(1)");
    let _session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    rig.save(
        "const main = surface('Main', { grid: [2, 2] })
main.fader('A', { at: [0, 0] })
main.fader('B', { at: [0, 0] })
main.fader('C', { at: [2, 0] })
main.fader('A', { at: [1, 1] })",
    );
    rig.wait("errors", |_| rig.errors().len() >= 3);
    let errors = rig.errors();
    assert_eq!(
        errors[..3],
        [
            "src/main.ts:5:6: 'B' on surface 'Main' overlaps 'A' (at src/main.ts:4:6), at [0, 0]",
            "src/main.ts:6:6: 'C' on surface 'Main' does not fit: it ends at column 3 and row 1, but the grid has 2 columns and 2 rows",
            "src/main.ts:7:6: 'A' on surface 'Main' has the id 'A', and so does 'A' (at src/main.ts:4:6). Give one of them another id",
        ]
    );
    rig.wait("the last good version", |values| values[0] == 255);
}

/// Takes a while to load.
const SLOW: &str = "const start = Date.now(); while (Date.now() - start < 1000);";

#[test]
fn buttons_work_while_code_loads() {
    let code = "const main = surface('Main')
const flash = main.button('Flash', { at: [0, 0] })
const toggle = main.button('Toggle', { at: [1, 0], mode: 'toggle' })
a.dimmer.set(() => flash.value ? 1 : 0)
b.dimmer.set(() => toggle.value ? 1 : 0)";
    let rig = Rig::new(&format!("{code}; c.dimmer.set(0)"));
    let session = rig.open();
    rig.wait("output", |values| values == [0, 0, 0]);
    rig.press(&session, "Flash", true);
    rig.wait("the flash", |values| values == [255, 0, 0]);

    rig.save(&format!("{SLOW}{code}; c.dimmer.set(1)"));
    rig.wait("loading", |_| {
        session.script().state == ScriptState::Loading
    });
    rig.press(&session, "Toggle", true);
    rig.press(&session, "Toggle", false);
    rig.press(&session, "Flash", false);
    rig.wait("the code that is running", |values| values == [0, 255, 0]);
    // The new code knows what has happened meanwhile, from its first frames on.
    rig.wait("the new code", |values| values[2] == 255);
    for values in rig.watch(Duration::from_millis(500)).split_off(3) {
        assert_eq!(values, [0, 255, 255]);
    }

    // It can be held meanwhile.
    rig.press(&session, "Flash", true);
    rig.wait("the flash", |values| values == [255, 255, 255]);
    rig.save(&format!("{SLOW}{code}; c.dimmer.set(0.2)"));
    rig.wait("the newer code", |values| {
        assert_eq!(values[..2], [255, 255]);
        values[2] == 51
    });
    rig.press(&session, "Flash", false);
    rig.wait("the release", |values| values == [0, 255, 51]);
}

#[test]
fn a_button_that_stops_the_code_does_not_do_so_again_and_again() {
    let rig = Rig::new(
        "const main = surface('Main')
const bomb = main.button('Bomb', { at: [0, 0] })
bomb.onPress(() => { const all: unknown[] = []; for (;;) all.push(new Array(1000).fill(1)) })
a.dimmer.set(() => bomb.value ? 0.2 : 1)",
    );
    let session = rig.open_with(SessionOptions {
        restart_after: Duration::ZERO,
        ..SessionOptions::default()
    });
    rig.wait("output", |values| values[0] == 255);
    rig.press(&session, "Bomb", true);
    rig.press(&session, "Bomb", false);
    rig.wait("the code being started again", |_| {
        session.script().state == ScriptState::Running && !rig.errors().is_empty()
    });
    for values in rig.watch(Duration::from_secs(1)) {
        assert_eq!(values[0], 255);
    }
    assert_eq!(session.script().state, ScriptState::Running);
    // On a slow machine, the handler is also stopped for taking too long.
    let errors = rig.errors();
    let stops = errors.iter().filter(|error| error.contains("memory"));
    assert_eq!(stops.count(), 1, "{errors:?}");
}

#[test]
fn what_code_changes_while_other_code_loads_is_not_lost() {
    let code = "const main = surface('Main')
const fader = main.fader('Fader', { at: [0, 0] })
const other = main.fader('Other', { at: [1, 0] })
fader.onChange((v) => { other.value = v / 2 })
a.dimmer.set(fader)
b.dimmer.set(other)";
    let rig = Rig::new(&format!("{code}; c.dimmer.set(0)"));
    let session = rig.open();
    rig.wait("output", |values| values == [0, 0, 0]);
    // It loads for a second after it has read their values.
    rig.save(&format!("{code}; {SLOW} c.dimmer.set(1)"));
    rig.wait("loading", |_| {
        session.script().state == ScriptState::Loading
    });
    std::thread::sleep(Duration::from_millis(500));
    rig.set(&session, "Fader", ControlValue::Number(0.8));
    rig.wait("the code that is running", |values| values == [204, 102, 0]);
    rig.wait("the new code", |values| values[2] == 255);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        rig.value(&session, "Other"),
        Some(ControlValue::Number(0.4))
    );
    rig.wait("its first frames", |values| values == [204, 102, 255]);
}

#[test]
fn code_reacts_to_what_is_moved_before_it_declares_it() {
    let code = |start: &str| {
        format!(
            "{start} const fader = surface('Main').fader('Fader', {{ at: [0, 0] }})
fader.onChange((v) => a.dimmer.set(v))"
        )
    };
    let rig = Rig::new(&code(""));
    let session = rig.open();
    rig.wait("output", |values| values[2] == 0);
    rig.wait("the first load", |_| {
        session.script().state == ScriptState::Running
    });
    rig.save(&code(&format!("c.dimmer.set(1); {SLOW}")));
    rig.wait("loading", |_| {
        session.script().state == ScriptState::Loading
    });
    std::thread::sleep(Duration::from_millis(300));
    rig.set(&session, "Fader", ControlValue::Number(0.8));
    rig.wait("the new code", |values| values[2] == 255);
    rig.wait("its handler", |values| values[0] == 204);
}
