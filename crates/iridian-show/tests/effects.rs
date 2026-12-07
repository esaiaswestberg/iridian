//! Effects. What is sent goes to loopback.

mod common;

use std::time::{Duration, Instant};

use common::Rig;
use iridian_core::control::ControlValue;

/// The first value of packets until it is something.
#[track_caller]
fn until(rig: &Rig, end: u8) -> Vec<u8> {
    let start = Instant::now();
    let mut seen = Vec::new();
    while seen.last() != Some(&end) {
        seen.push(rig.next()[0]);
        assert!(start.elapsed() < Duration::from_secs(10), "{seen:?}");
    }
    seen
}

#[test]
fn effects_fade_in_and_out() {
    let rig = Rig::new(
        "const main = surface('Main')
const level = main.button('Level', { at: [0, 0] })
const fast = main.button('Fast', { at: [1, 0], mode: 'toggle' })
const size = main.fader('Size', { at: [2, 0], default: 1 })
const other = main.button('Other', { at: [3, 0], mode: 'trigger' })
a.dimmer.set(0.2)
const full = sdk.effect('Full', { target: a, attributes: { dimmer: 1 }, layer: sdk.layer('top', { priority: 20, blend: 'ltp' }), fadeIn: 1, fadeOut: 0.5, size })
level.bind(full)
const half = sdk.effect('Half', { target: b, attributes: { dimmer: () => 0.5 } })
fast.bind(half)
other.bind(half)
c.dimmer.set(() => half.running ? 1 : 0)",
    );
    let session = rig.open();
    rig.wait("the base", |values| values == [51, 0, 0]);
    rig.press(&session, "Level", true);
    rig.wait("the start of the fade", |values| values[0] > 51);
    let seen = until(&rig, 255);
    assert!(
        seen.is_sorted() && (30..=46).contains(&seen.len()),
        "{seen:?}"
    );
    rig.set(&session, "Size", ControlValue::Number(0.5));
    rig.wait("half of it", |values| values[0] == 153);
    rig.set(&session, "Size", ControlValue::Number(1.0));
    rig.wait("all of it", |values| values[0] == 255);
    rig.press(&session, "Level", false);
    rig.wait("the start of the fade", |values| values[0] < 255);
    let seen = until(&rig, 51);
    assert!(
        seen.is_sorted_by(|a, b| a >= b) && (14..=25).contains(&seen.len()),
        "{seen:?}"
    );

    // Buttons that stay on show whether it is running.
    rig.press(&session, "Fast", true);
    rig.wait("the other effect", |values| values[1..] == [128, 255]);
    rig.press(&session, "Fast", false);
    rig.wait_for(&session, "Fast", ControlValue::Bool(true));
    rig.press(&session, "Other", true);
    rig.wait("it being stopped", |values| values[1..] == [0, 0]);
    rig.wait_for(&session, "Fast", ControlValue::Bool(false));
    rig.press(&session, "Other", false);
    rig.press(&session, "Other", true);
    rig.wait("it being started", |values| values[1..] == [128, 255]);
    rig.wait_for(&session, "Fast", ControlValue::Bool(true));
}

/// The value that is behind another by a number of steps, for a ramp.
fn behind(value: u8, thirds: f64) -> f64 {
    (f64::from(value) / 255.0 - thirds / 3.0).rem_euclid(1.0)
}

#[test]
fn effects_fan_across_groups_and_follow_the_tempo() {
    let rig = Rig::new(
        "const main = surface('Main')
const speed = main.fader('Speed', { at: [0, 0], range: [0, 2], default: 1 })
const bpm = main.fader('BPM', { at: [1, 0], range: [0, 240], default: 0 })
sdk.tempo.bpm = 60
const all = sdk.group('all', [a, b])
const wave = sdk.effect('Wave', { target: all, attributes: { dimmer: sdk.ramp({ beats: 2 }).fan(sdk.group('order', [c, b, a])) } })
wave.start()
wave.speed = speed
wave.bpm = bpm
sdk.effect('Function', { target: c, attributes: { dimmer: ({ beat }) => beat / 2 % 1 }, speed, bpm }).start()",
    );
    let session = rig.open();
    let close = |a: u8, b: f64| {
        let off = (f64::from(a) / 255.0 - b).rem_euclid(1.0);
        off.min(1.0 - off) < 0.02
    };
    /// How far it moves per packet, in cycles.
    fn pace(packets: &[[u8; 3]]) -> f64 {
        let steps = packets.windows(2).map(|p| p[1][0].wrapping_sub(p[0][0]));
        steps.map(f64::from).sum::<f64>() / packets.len() as f64 / 256.0
    }
    let expect = |what: &str, pace_wanted: f64| {
        std::thread::sleep(Duration::from_millis(200));
        rig.watch(Duration::from_millis(100));
        let packets = rig.watch(Duration::from_secs(1));
        for [a, b, _] in &packets {
            assert!(close(*b, behind(*a, -1.0)), "{what} {packets:?}");
        }
        let fit = packets
            .iter()
            .filter(|[a, _, c]| close(*c, behind(*a, -2.0)));
        assert!(fit.count() * 10 > packets.len() * 7, "{what} {packets:?}");
        let pace = pace(&packets) * 44.0;
        let slack = 0.05 + pace_wanted * 0.15;
        assert!((pace - pace_wanted).abs() < slack, "{what} {pace}");
    };
    rig.wait("output", |values| values[0] > 0);
    expect("the tempo", 0.5);
    rig.set(&session, "Speed", ControlValue::Number(2.0));
    expect("the speed", 1.0);
    rig.set(&session, "BPM", ControlValue::Number(180.0));
    expect("its own tempo", 3.0);
    rig.set(&session, "Speed", ControlValue::Number(0.0));
    expect("no speed", 0.0);
}

const CODE: &str = "const main = surface('Main')
const wave = main.button('Wave', { at: [0, 0], mode: 'toggle' })
const stop = main.button('Stop', { at: [1, 0], mode: 'trigger' })
const speed = main.fader('Speed', { at: [2, 0], range: [0, 2], default: 1 })
const first = sdk.effect('First', { target: a, attributes: { dimmer: sdk.triangle({ beats: 8 }) }, speed })
wave.bind(first)
const second = sdk.effect('Second', { target: b, attributes: { dimmer: 1 } })
second.start()
stop.onPress(() => second.stop())
const third = sdk.effect('Third', { target: c, attributes: { dimmer: 1 }, keepRunningOnReload: false })
main.button('Third', { at: [3, 0], mode: 'trigger' }).onPress(() => third.toggle())";

#[test]
fn effects_carry_on_when_the_code_is_loaded_again() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("the second effect", |values| values[1] == 255);
    rig.press(&session, "Wave", true);
    rig.set(&session, "Speed", ControlValue::Number(1.7));
    rig.press(&session, "Third", true);
    rig.wait("the others", |values| values[0] > 0 && values[2] == 255);
    rig.press(&session, "Stop", true);
    rig.wait("the second being stopped", |values| values[1] == 0);

    // The third does not carry on, and the second is not started again.
    rig.save(&format!("{CODE}\nconst more = 1"));
    rig.wait("the new code", |values| {
        assert_eq!(values[1], 0);
        values[2] == 0
    });
    let mut last = rig.next()[0];
    let mut smooth = |values: [u8; 3]| {
        // At most 3 per frame, but some can be skipped.
        assert!(values[0].abs_diff(last) < 20, "{values:?} {last}");
        assert_eq!(values[1], 0);
        last = values[0];
    };
    rig.watch(Duration::from_millis(500))
        .into_iter()
        .for_each(&mut smooth);
    rig.wait_for(&session, "Wave", ControlValue::Bool(true));

    // Nor does anything jump when changes are applied.
    session.set_locked(true);
    rig.save(&format!("{CODE}\nc.dimmer.set(0.2)"));
    rig.watch(Duration::from_millis(1000))
        .into_iter()
        .for_each(&mut smooth);
    session.apply_changes();
    let packets = rig.watch(Duration::from_secs(2));
    assert_eq!(packets.last().unwrap()[2], 51, "{:?}", rig.errors());
    packets.into_iter().for_each(&mut smooth);

    // One that is gone stops, and is new when it comes back.
    session.set_locked(false);
    rig.save("c.dimmer.set(1)");
    rig.wait("no effects", |values| values == [0, 0, 255]);
    rig.save(CODE);
    rig.wait("new effects", |values| values[1] == 255);
}

#[test]
fn effects_that_start_later_are_on_top() {
    let rig = Rig::new(
        "const main = surface('Main')
const start = (name: string, value: number, at: number) => {
  const effect = sdk.effect(name, { target: a, attributes: { dimmer: value }, layer: sdk.layer('fx', { blend: 'ltp' }) })
  main.button(name, { at: [at, 0] }).bind(effect)
}
sdk.layer('fx', { blend: 'ltp' })
start('A', 0.2, 0)
start('B', 0.4, 1)".replace("layer: sdk.layer('fx', { blend: 'ltp' })", "layer: 'fx'").as_str(),
    );
    let session = rig.open();
    rig.wait("nothing", |values| values[0] == 0);
    for (button, pressed, expected) in [
        ("B", true, 102),
        ("A", true, 51),
        ("B", false, 51),
        ("B", true, 102),
        ("B", false, 51),
        ("A", false, 0),
    ] {
        rig.press(&session, button, pressed);
        rig.wait(button, |values| values[0] == expected);
        rig.wait_for(&session, button, ControlValue::Bool(pressed));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(
            rig.watch(Duration::from_millis(100)).pop().unwrap()[0],
            expected
        );
    }
}

#[test]
fn mistakes_are_reported() {
    for (code, expected) in [
        (
            "sdk.effect('x', { target: a, attributes: { pan: sdk.sine() } } as any)",
            "src/main.ts:3:5: Error: Fixture 'f1' has no pan",
        ),
        (
            "for (const i of [1, 2]) sdk.effect('x', { target: a, attributes: {} })",
            "src/main.ts:3:29: Error: There is already an effect named 'x', at src/main.ts:3:29",
        ),
        (
            "sdk.effect('x', { target: a, attributes: {}, layer: 'nope' })",
            "src/main.ts:3:5: There is no layer 'nope'. Make one with layer('nope')",
        ),
        (
            "sdk.effect('x', { target: 1, attributes: { dimmer: 1 } } as any)",
            "src/main.ts:3:5: TypeError: An effect's target must be a fixture or a group, not 1",
        ),
    ] {
        let rig = Rig::new(code);
        let _session = rig.open();
        for _ in 0..500 {
            if !rig.errors().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(rig.errors(), [expected], "{code}");
    }
}
