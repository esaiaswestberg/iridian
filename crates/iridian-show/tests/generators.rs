//! Generators. What is sent goes to loopback.

mod common;

use std::time::Duration;

use common::Rig;
use iridian_core::control::ControlValue;

/// The same as `sine()` in JavaScript.
const JS_SINE: &str = "const wave = (x: number) => (1 - Math.cos(x * 2 * Math.PI)) / 2";

#[track_caller]
fn assert_close(a: u8, b: u8) {
    assert!(a.abs_diff(b) <= 1, "{a} {b}");
}

#[test]
fn a_generator_does_what_a_function_does() {
    let rig = Rig::new(&format!(
        "{JS_SINE}
sdk.tempo.bpm = 90
a.dimmer.set(sdk.sine({{ beats: 2 }}))
b.dimmer.set(({{ beat }}) => wave(beat / 2))
c.dimmer.set(sdk.sine({{ bpm: 30, from: 0.2, to: 0.4 }}))"
    ));
    let _session = rig.open();
    rig.wait("output", |values| values[0] > 0);
    let packets = rig.watch(Duration::from_secs(3));
    for [a, b, c] in &packets {
        assert_close(*a, *b);
        assert!((51..=102).contains(c), "{c}");
    }
    let highest = packets.iter().map(|values| values[0]).max();
    let lowest = packets.iter().map(|values| values[0]).min();
    assert!(highest > Some(250) && lowest < Some(5));
}

#[test]
fn generators_carry_on_whatever_the_code_does() {
    let code = format!(
        "{JS_SINE}
const hang = surface('Main').button('Hang', {{ at: [0, 0] }})
hang.onPress(() => {{ for (;;); }})
a.dimmer.set(sdk.sine({{ hz: 0.7 }}))
b.dimmer.set(({{ time }}) => wave(time * 0.7))
c.dimmer.set(sdk.sine({{ bpm: () => 42 }}))"
    );
    let rig = Rig::new(&code);
    let session = rig.open();
    rig.wait("output", |values| values[0] > 0);
    for [a, b, c] in rig.watch(Duration::from_secs(1)) {
        assert_close(a, b);
        assert_close(a, c);
    }
    rig.press(&session, "Hang", true);
    let packets = rig.watch(Duration::from_millis(600));
    let frozen = packets.chunk_by(|a, b| a[1] == b[1]).map(<[_]>::len);
    assert!(frozen.max() > Some(5), "{packets:?}");
    for pair in packets.windows(2) {
        assert!(pair[0][0].abs_diff(pair[1][0]) < 20, "{packets:?}");
        assert_close(pair[1][0], pair[1][2]);
    }

    // Nothing jumps when it is loaded again.
    rig.save(&format!("{code}\nconst more = 1"));
    for [a, _, c] in rig.watch(Duration::from_secs(1)) {
        assert_close(a, c);
    }
}

#[test]
fn signals_change_generators() {
    let code = "const main = surface('Main')
const speed = main.fader('Speed', { at: [0, 0], range: [0, 600], default: 60 })
const top = main.fader('Top', { at: [1, 0], default: 1 })
a.dimmer.set(sdk.sine({ bpm: speed }))
b.dimmer.set(sdk.sine({ from: top, to: top }))";
    let rig = Rig::new(code);
    let session = rig.open();
    rig.wait("output", |values| values[1] == 255);
    rig.set(&session, "Top", ControlValue::Number(0.2));
    rig.wait("the top", |values| values[1] == 51);

    // Faster and slower, but always without a jump.
    let mut last = rig.next()[0];
    for (speed, steepest) in [(60.0, 25), (120.0, 45), (0.0, 45), (30.0, 12)] {
        rig.set(&session, "Speed", ControlValue::Number(speed));
        for (i, values) in rig
            .watch(Duration::from_millis(700))
            .into_iter()
            .enumerate()
        {
            let steepest = if i < 5 { 45 } else { steepest };
            assert!(values[0].abs_diff(last) <= steepest, "{values:?} {last}");
            last = values[0];
        }
    }
    let before = rig.next();
    rig.set(&session, "Speed", ControlValue::Number(0.0));
    std::thread::sleep(Duration::from_millis(100));
    rig.wait("a stop", |values| values[0] == rig.next()[0]);
    let stopped = rig.next()[0];
    // Also when the code is loaded again.
    rig.save(&format!("{code}\nc.dimmer.set(1)"));
    rig.wait("the new code", |values| {
        assert_close(values[0], stopped);
        values[2] == 255
    });
    for values in rig.watch(Duration::from_millis(500)) {
        assert_close(values[0], stopped);
    }
    assert!(before[1] == 51);
}

#[test]
fn mistakes_are_reported() {
    for (code, expected) in [
        (
            "a.dimmer.set(sdk.sine({ beats: NaN }))",
            "src/main.ts:3:10: TypeError: The beats of sine() must be a number, not NaN",
        ),
        (
            "a.dimmer.set(sdk.sine({ from: 'red' }) as any)",
            "src/main.ts:3:10: TypeError: The dimmer of fixture 'f1' must be a number, not \"red\"",
        ),
        (
            "a.dimmer.set(sdk.sine({ bpm: () => 'fast' } as any))",
            "src/main.ts:3:10: TypeError: The bpm of sine() must be a number, not \"fast\"",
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
