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

/// On a busy machine, code can be a frame late.
#[track_caller]
fn assert_mostly_close(packets: &[[u8; 3]]) {
    let close = packets.iter().filter(|[a, b, _]| a.abs_diff(*b) <= 1);
    assert!(close.count() * 10 >= packets.len() * 7, "{packets:?}");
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
    assert_mostly_close(&packets);
    for [_, _, c] in &packets {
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
    let packets = rig.watch(Duration::from_secs(1));
    assert_mostly_close(&packets);
    for [a, _, c] in packets {
        assert_close(a, c);
    }
    rig.press(&session, "Hang", true);
    let packets = rig.watch(Duration::from_millis(600));
    let frozen = packets.chunk_by(|a, b| a[1] == b[1]).map(<[_]>::len);
    assert!(frozen.max() > Some(5), "{packets:?}");
    for pair in packets.windows(2) {
        // At most 13 per frame, but some can be skipped.
        assert!(pair[0][0].abs_diff(pair[1][0]) < 50, "{packets:?}");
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
    for speed in [60.0, 120.0, 0.0, 30.0] {
        rig.set(&session, "Speed", ControlValue::Number(speed));
        for values in rig.watch(Duration::from_millis(700)) {
            // At most 36 per frame, but one can be skipped.
            assert!(values[0].abs_diff(last) <= 80, "{values:?} {last}");
            last = values[0];
        }
    }
    rig.set(&session, "Speed", ControlValue::Number(0.0));
    let stopped = rig.watch(Duration::from_millis(500)).pop().unwrap()[0];
    // Also when the code is loaded again.
    rig.save(&format!("{code}\nc.dimmer.set(1)"));
    rig.wait("the new code", |values| {
        assert_close(values[0], stopped);
        values[2] == 255
    });
    for values in rig.watch(Duration::from_millis(500)) {
        assert_close(values[0], stopped);
    }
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

#[test]
fn all_generators_work() {
    let rig = Rig::new(
        "const { gen, noise, ramp, random, saw, square, steps, triangle } = sdk
const [d, e, f, g, h, i] = [4, 5, 6, 7, 8, 9].map((n) => fixture(Dimmer, { id: `f${n}`, universe: 1, address: n }))
a.dimmer.set(square({ duty: 0.25 }))
b.dimmer.set(saw())
c.dimmer.set(ramp({ beats: 2 }))
d!.dimmer.set(triangle())
sdk.group('two', [e!, f!]).dimmer.set(random())
g!.dimmer.set(noise())
h!.dimmer.set(steps([0.2, signal(0.4), 1], { beats: 0.5 }))
i!.dimmer.set(gen(({ beat, index, count }) => (beat + index) / count % 1))",
    );
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    let mut seen = Vec::new();
    let mut last = 0;
    while seen.len() < 80 {
        let frame = session.frame();
        if frame.number == last {
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        last = frame.number;
        let beat = frame.time.as_secs_f64() * 2.0;
        seen.push((beat, frame.universes[0].slots[..9].to_vec()));
    }
    // Close to when it starts again, it depends on what is rounded how.
    let near = |a: u8, b: f64| (f64::from(a) - b * 255.0).abs() < 2.0;
    for (beat, values) in &seen {
        let at = beat.fract();
        if !(0.01..0.99).contains(&((at * 4.0).fract())) {
            continue;
        }
        assert_eq!(values[0], if at < 0.25 { 255 } else { 0 }, "{beat}");
        assert!(near(values[1], 1.0 - at), "{beat} {values:?}");
        assert!(near(values[2], (beat / 2.0).fract()), "{beat} {values:?}");
        assert!(near(values[3], 1.0 - (at * 2.0 - 1.0).abs()));
        let step = [0.2, 0.4, 1.0][(beat * 2.0) as usize % 3];
        assert!(near(values[7], step), "{beat} {values:?}");
        assert!(near(values[8], at), "{beat} {values:?}");
    }
    for pair in seen.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.0.floor() == b.0.floor() {
            assert_eq!(a.1[4..6], b.1[4..6], "it only changes with the beat");
        }
    }
    assert!(seen.iter().all(|(_, values)| values[4] != values[5]));
    seen.dedup_by_key(|(_, values)| values[4]);
    assert!(seen.len() > 2);
}

#[test]
fn colors_are_mixed_like_elsewhere() {
    let rig = Rig::new(
        "const par = sdk.fixture(sdk.defineFixture({
  name: 'Par', manufacturer: 'Test', shape: 'par',
  modes: { rgb: [
    { name: 'Dimmer', attribute: 'dimmer' },
    { name: 'Red', attribute: 'color.red' },
    { name: 'Green', attribute: 'color.green' },
    { name: 'Blue', attribute: 'color.blue' },
  ] },
}), { id: 'par', universe: 1, address: 100 })
par.dimmer.set(1)
par.color.set(sdk.ramp({ hz: 1e-6, from: 'red', to: 'blue' }), { layer: 'fx' })
const other = sdk.fixture(par.definition, { id: 'other', universe: 1, address: 110 })
other.dimmer.set(1)
other.color.set(sdk.steps([sdk.mix('red', 'blue', 0.5)]))
const third = sdk.fixture(par.definition, { id: 'third', universe: 1, address: 120 })
third.dimmer.set(1)
third.color.set(sdk.square({ from: 'red', to: 'blue', duty: 0 }))
a.dimmer.set(1)",
    );
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    std::thread::sleep(Duration::from_millis(50));
    let frame = session.frame();
    let slots = &frame.universes[0].slots;
    assert_eq!(slots[99..103], [255, 255, 0, 0], "{:?}", rig.errors());
    assert_eq!(slots[119..123], [255, 255, 0, 0]);
    let [red, green, blue] = [slots[110], slots[111], slots[112]];
    assert!(red > 50 && blue > 50 && green < 60, "{red} {green} {blue}");
}

/// Two bars with four cells, and what to do with them. The bars are the wrong way around.
fn bars(code: &str) -> String {
    format!(
        "const Bar = sdk.defineFixture({{
  name: 'Bar', manufacturer: 'Test', shape: 'bar', cells: {{ columns: 4, spacing: 0.1 }},
  modes: {{ all: [0, 1, 2, 3].map((cell) => ({{ name: `Cell ${{cell}}`, attribute: 'dimmer' as const, cell }})) }},
}})
const [right, left] = [1, -1].map((x, i) => fixture(Bar, {{ id: `bar${{i}}`, universe: 1, address: 100 + i * 10, position: [x, 0, 0] }})) as any[]
const bars = sdk.group('bars', [right, left])
const ramp = sdk.steps([0.2, 0.4, 0.6, 0.8], {{ beats: 1e9 }})
a.dimmer.set(1)
{code}"
    )
}

/// The levels of the cells of the right bar and then of the left one, in fifths.
fn levels(code: &str) -> [u8; 8] {
    let rig = Rig::new(&bars(code));
    let session = rig.open();
    rig.wait("output", |values| values[0] == 255);
    std::thread::sleep(Duration::from_millis(50));
    let frame = session.frame();
    let slots = &frame.universes[0].slots;
    assert_eq!(rig.errors(), [""; 0]);
    let all = [&slots[99..103], &slots[109..113]].concat();
    let all: Vec<u8> = all.iter().map(|value| value / 51).collect();
    all.try_into().unwrap()
}

#[test]
fn operators_work_with_cells_and_orders() {
    for (code, expected) in [
        // Those that come later are behind, so they are at the end of the steps.
        (
            "bars.cells().dimmer.set(ramp.fan())",
            [1, 4, 4, 3, 3, 2, 2, 1],
        ),
        (
            "bars.cells().dimmer.set(ramp.fan(bars.cells().leftToRight()))",
            [3, 2, 2, 1, 1, 4, 4, 3],
        ),
        // All cells of a bar are in the same place.
        ("bars.dimmer.set(ramp.fan())", [1, 1, 1, 1, 3, 3, 3, 3]),
        (
            "bars.dimmer.set(ramp.fan(bars.cells()))",
            [1, 4, 4, 3, 3, 2, 2, 1],
        ),
        (
            "bars.cells().dimmer.set(ramp.fan(bars.leftToRight()))",
            [3, 3, 3, 3, 1, 1, 1, 1],
        ),
        (
            "bars.cells().dimmer.set(ramp.fan(-1))",
            [1, 1, 2, 2, 3, 3, 4, 4],
        ),
        (
            "bars.cells().dimmer.set(ramp.fan(-1).offset(0.25))",
            [2, 2, 3, 3, 4, 4, 1, 1],
        ),
        (
            "bars.cells().mirrored().dimmer.set(ramp.fan(-1))",
            [1, 2, 3, 4, 4, 3, 2, 1],
        ),
        (
            "bars.cells().dimmer.set(ramp.fan(-1).blocks(4))",
            [1, 1, 1, 1, 3, 3, 3, 3],
        ),
        (
            "bars.dimmer.set(1); bars.cells().dimmer.set(ramp.fan(-1).every(2))",
            [1, 5, 2, 5, 3, 5, 4, 5],
        ),
        (
            "bars.cells().dimmer.set(ramp.scale(1, 0).fan(-1))",
            [4, 4, 3, 3, 2, 2, 1, 1],
        ),
        // What comes before reverse() is turned around, so this is the same as fan(1).
        (
            "bars.cells().dimmer.set(ramp.offset(0.1).reverse().fan(-1))",
            [1, 4, 4, 3, 3, 2, 2, 1],
        ),
        // The same with a function.
        (
            "const all = bars.cells(); all.dimmer.set(0.2); all.dimmer.set(sdk.gen(({ index, count }) => index / count + 0.2).blocks(2).every(2).scale(0, 0.8))",
            [0, 0, 1, 1, 2, 2, 1, 1],
        ),
        (
            "bars.dimmer.set(sdk.gen(({ beat }) => beat > 1e6 ? 1 : 0.4).fan(-2e7).offset(() => 0))",
            [2, 2, 2, 2, 5, 5, 5, 5],
        ),
    ] {
        assert_eq!(levels(code), expected, "{code}");
    }
}
