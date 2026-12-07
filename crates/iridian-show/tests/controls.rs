//! Controls in a running show. What is sent goes to loopback.

mod common;

use common::Rig;
use iridian_core::control::ControlValue;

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
