//! How layers are merged. What is sent goes to loopback.

mod common;

use common::Rig;
use iridian_core::control::ControlValue;

#[test]
fn layers_are_merged() {
    let rig = Rig::new(
        "const { layer } = sdk
layer('fx', { blend: 'ltp' })
layer('strobe', { priority: 50, blend: 'override' })
layer('flash', { priority: 60 })
layer('master', { priority: 90, blend: 'multiply', attributes: ['dimmer'] })
for (const f of [a, b, c]) f.dimmer.set(0.8)
a.dimmer.set(0.4, { layer: 'fx' })
b.dimmer.set(() => 1, { layer: 'cues' })
c.dimmer.set(0.4, { layer: 'strobe' })
c.dimmer.set(1, { layer: 'flash' })
for (const f of [a, b, c]) f.dimmer.set(0.5, { layer: 'master' })",
    );
    let _session = rig.open();
    rig.wait("the layers", |values| values == [51, 128, 51]);
}

#[test]
fn layers_can_be_faded_and_released() {
    let rig = Rig::new(
        "const main = surface('Main')
const level = main.fader('Level', { at: [0, 0], default: 1 })
const master = main.fader('Master', { at: [1, 0], default: 1 })
const release = main.button('Release', { at: [2, 0], mode: 'trigger' })
const all = main.button('All', { at: [3, 0], mode: 'trigger' })
const set = main.button('Set', { at: [4, 0], mode: 'trigger' })
const top = sdk.layer('top', { priority: 20, blend: 'ltp', level })
sdk.output.grandMaster = master
a.dimmer.set(0.2)
a.dimmer.set(1, { layer: top })
b.dimmer.set(() => 1, { layer: 'top' })
release.onPress(() => a.dimmer.release({ layer: top, fade: 1 }))
set.onPress(() => a.dimmer.set(0.6, { layer: top }))
all.onPress(() => top.release())
c.dimmer.set(() => a.dimmer.output)",
    );
    let session = rig.open();
    rig.wait("full", |values| values == [255, 255, 255]);
    rig.set(&session, "Level", ControlValue::Number(0.5));
    rig.wait("the level", |values| values == [153, 128, 153]);
    rig.set(&session, "Master", ControlValue::Number(0.5));
    // The third is what the first is sent with, so the master dims it twice.
    rig.wait("the grand master", |values| values == [77, 64, 38]);
    rig.set(&session, "Master", ControlValue::Number(1.0));
    rig.set(&session, "Level", ControlValue::Number(1.0));
    rig.wait("full again", |values| values == [255, 255, 255]);

    rig.press(&session, "Release", true);
    let mut seen = Vec::new();
    rig.wait("a fade", |values| values[0] < 255);
    loop {
        let [value, ..] = rig.next();
        seen.push(value);
        if value == 51 {
            break;
        }
        assert!(seen.len() < 100, "{seen:?}");
    }
    assert!(seen.is_sorted_by(|a, b| a >= b), "{seen:?}");
    // It takes a second, and there are 44 packets in that.
    assert!((35..=46).contains(&seen.len()), "{seen:?}");
    rig.press(&session, "Set", true);
    rig.wait("set again", |values| values == [153, 255, 153]);
    rig.press(&session, "All", true);
    rig.wait("all released", |values| values == [51, 0, 51]);
}

#[test]
fn mistakes_are_reported() {
    for (code, expected) in [
        (
            "a.dimmer.set(1, { layer: 'nope' })",
            "src/main.ts:3:10: There is no layer 'nope'. Make one with layer('nope')",
        ),
        (
            "sdk.layer('x', { priority: 1 }); sdk.layer('x', { priority: 2 })",
            "src/main.ts:3:38: There is already a layer named 'x'",
        ),
        (
            "sdk.layer('x', {})",
            "src/main.ts:3:5: Error: The layer 'x' needs a priority. Those that are higher are on top",
        ),
        (
            "sdk.layer('x', { priority: 1, blend: 'max' })",
            "src/main.ts:3:5: TypeError: The blend of layer 'x' must be 'htp', 'ltp', 'override', 'add' or 'multiply', not \"max\"",
        ),
    ] {
        let rig = Rig::new(code);
        let _session = rig.open();
        for _ in 0..500 {
            if !rig.errors().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(rig.errors(), [expected], "{code}");
    }
}
