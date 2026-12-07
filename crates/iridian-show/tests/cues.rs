//! Cue stacks. What is sent goes to loopback.

mod common;

use std::time::Duration;

use common::Rig;
use iridian_core::control::ControlValue;

/// Buttons for a stack named `song`.
const BUTTONS: &str = "
const main = surface('Main')
const button = (name: string, at: number, run: () => void) => main.button(name, { at: [at, 0], mode: 'trigger' }).onPress(run)
button('Go', 0, () => song.go())
button('Back', 1, () => song.back())
button('Release', 2, () => song.release(0.5))
button('To C', 3, () => song.goTo('C'))
const at = main.select('At', { at: [0, 1], options: ['none', 'A', 'B', 'C', 'Out'] })
onChange(() => song.current, (name: string | null) => { at.value = name ?? 'none' })";

fn song(cues: &str, more: &str) -> String {
    format!(
        "const song: any = sdk.cueStack('Song', {{ {more}, cues: [
  {cues}
] }})
{BUTTONS}"
    )
}

/// Presses a button, and waits for what the look is after that.
#[track_caller]
fn press(rig: &Rig, session: &iridian_show::Session, button: &str, look: [u8; 3]) {
    rig.press(session, button, true);
    rig.press(session, button, false);
    rig.wait(button, |values| values == look);
    std::thread::sleep(Duration::from_millis(150));
    rig.watch(Duration::from_millis(60));
    assert_eq!(rig.next(), look, "{button}");
}

const LOOKS: &str = "sdk.cue('A', { fade: 0.1 }, () => { a.dimmer.set(0.2); b.dimmer.set(0.4) }),
  sdk.cue('B', { fade: 0.1 }, () => { a.dimmer.set(0.6); c.dimmer.set(0.8) }),
  sdk.cue('C', () => { b.dimmer.set(1) }),
  sdk.cue('Out', { fade: 0.1, release: true })";

#[test]
fn values_track_through_cues() {
    let rig = Rig::new(&song(LOOKS, "tracking: true"));
    let session = rig.open();
    rig.wait("nothing", |values| values == [0, 0, 0]);
    press(&rig, &session, "Back", [0, 0, 0]);
    for look in [
        [51, 102, 0],
        [153, 102, 204],
        [153, 255, 204],
        [0, 0, 0],
        [51, 102, 0],
    ] {
        press(&rig, &session, "Go", look);
    }
    press(&rig, &session, "Back", [51, 102, 0]);
    // Also if those in between are left out.
    press(&rig, &session, "To C", [153, 255, 204]);
    press(&rig, &session, "Back", [153, 102, 204]);
    press(&rig, &session, "Back", [51, 102, 0]);
    rig.wait_for(&session, "At", ControlValue::Text("A".into()));
    press(&rig, &session, "Release", [0, 0, 0]);
    rig.wait_for(&session, "At", ControlValue::Text("none".into()));
    press(&rig, &session, "Go", [51, 102, 0]);
    assert_eq!(rig.errors(), [""; 0]);
}

#[test]
fn without_tracking_cues_are_complete() {
    let cues = LOOKS.split(",\n  sdk.cue('Out'").next().unwrap();
    let rig = Rig::new(&song(cues, "tracking: false"));
    let session = rig.open();
    rig.wait("nothing", |values| values == [0, 0, 0]);
    for look in [[51, 102, 0], [153, 0, 204], [0, 255, 0]] {
        press(&rig, &session, "Go", look);
    }
    // There is no other.
    press(&rig, &session, "Go", [0, 255, 0]);
}

#[test]
fn cues_fade_and_are_on_top_of_what_code_sets() {
    let rig = Rig::new(&format!(
        "a.dimmer.set(0.2)\nsdk.layer('cues', {{ blend: 'ltp' }})\n{}",
        song(
            "sdk.cue('A', { fade: 1 }, () => { a.dimmer.set(1); b.dimmer.set(1) }),
  sdk.cue('B', { fade: 1 }, () => { a.dimmer.set(0); c.dimmer.set(sdk.signal(1)) }),
  sdk.cue('C', () => { a.dimmer.release(); b.dimmer.release() })",
            "tracking: true"
        )
    ));
    let session = rig.open();
    rig.wait("the base", |values| values == [51, 0, 0]);
    rig.press(&session, "Go", true);
    rig.wait("the fade", |values| values[1] > 0);
    let start = std::time::Instant::now();
    let mut last = [51, 0, 0];
    let mut seen = 0;
    while last[1] < 180 {
        let values = rig.next();
        assert!(
            values[0] >= last[0] && values[1] >= last[1],
            "{values:?} {last:?}"
        );
        // 0.2 to 1 and 0 to 1 alike.
        let expected = 51.0 + f64::from(values[1]) * 0.8;
        assert!((f64::from(values[0]) - expected).abs() < 2.0, "{values:?}");
        last = values;
        seen += 1;
    }
    let time = start.elapsed().as_secs_f64();
    assert!((0.5..1.0).contains(&time) && seen > 15, "{time} {seen}");
    // It carries on from wherever it is, and what the next one leaves alone finishes its own fade.
    rig.press(&session, "Go", false);
    rig.press(&session, "Go", true);
    let packets = rig.watch(Duration::from_millis(1500));
    for pair in packets.windows(2) {
        assert!(pair[0][0].abs_diff(pair[1][0]) < 50, "{packets:?}");
        assert!(pair[0][1] <= pair[1][1], "{packets:?}");
    }
    let full = packets.iter().position(|values| values[1] == 255).unwrap();
    assert!(packets[full][2] < 150, "{packets:?}");
    assert_eq!(packets.last(), Some(&[0, 255, 255]));
    rig.press(&session, "Go", false);
    press(&rig, &session, "Go", [51, 0, 255]);
}

#[test]
fn cues_do_things_when_they_are_gone_to() {
    let rig = Rig::new(&(song(
        "sdk.cue('A', () => { wave.start(); count.value = count.value + 1 }),
  sdk.cue('B', () => { wave.stop(); level.value = 0.4; other.go() }),
  sdk.cue('C', () => { level.value = 1 })",
        "layer: 'cues'",
    ) + "
const count = sdk.signal(0)
const level = main.fader('Level', { at: [5, 0], size: [1, 3] })
const wave = sdk.effect('Wave', { target: a, attributes: { dimmer: 1 } })
const other = sdk.cueStack('Other', { cues: [sdk.cue('X', () => c.dimmer.set(() => level.value))] })"));
    let session = rig.open();
    rig.wait("nothing", |values| values == [0, 0, 0]);
    // Nothing has happened while it loaded.
    rig.wait_for(&session, "Level", ControlValue::Number(0.0));
    press(&rig, &session, "Go", [255, 0, 0]);
    press(&rig, &session, "Go", [0, 0, 102]);
    press(&rig, &session, "Go", [0, 0, 255]);
    assert_eq!(rig.errors(), [""; 0]);
}

#[test]
fn positions_and_fades_carry_on_when_the_code_is_loaded_again() {
    let code = |cues: &str| song(cues, "tracking: true") + "\nsong.go()";
    let a = "sdk.cue('A', () => a.dimmer.set(0.2))";
    let b = "sdk.cue('B', { fade: 4 }, () => { a.dimmer.set(1); b.dimmer.set(0.4) })";
    let c = "sdk.cue('C', { fade: 4 }, () => c.dimmer.set(1))";
    let rig = Rig::new(&code(&[a, b, c].join(",")));
    let session = rig.open();
    rig.wait("the first cue", |values| values == [51, 0, 0]);
    rig.press(&session, "Go", true);
    rig.wait("the fade", |values| values[0] > 90);

    // With another cue in between, in the middle of the fade. Its GO does not count again.
    session.set_locked(true);
    let new = "sdk.cue('New', () => c.dimmer.set(0.8))";
    rig.save(&code(&[a, new, &b.replace("0.4", "0.6"), c].join(",")));
    std::thread::sleep(Duration::from_millis(700));
    session.apply_changes();
    let packets = rig.watch(Duration::from_secs(4));
    for pair in packets.windows(2) {
        // 1 or so per frame, but some can be skipped.
        let step = pair[1][0].checked_sub(pair[0][0]);
        assert!(step.is_some_and(|step| step < 20), "{packets:?}");
        assert!(pair[0][1] <= pair[1][1], "{packets:?}");
    }
    // What was not set before is there at once.
    assert_eq!(packets.last(), Some(&[255, 153, 204]), "{:?}", rig.errors());
    rig.wait_for(&session, "At", ControlValue::Text("B".into()));
    session.set_locked(false);

    // If its cue is gone, it stays in the same place.
    rig.save(&code(&[a, new, c].join(",")));
    rig.wait("the other cue", |values| values == [51, 0, 255]);
    rig.wait_for(&session, "At", ControlValue::Text("C".into()));
    rig.save("const nothing = 0");
    rig.wait("nothing", |values| values == [0, 0, 0]);
    rig.save(&code(a));
    rig.wait("a new stack", |values| values == [51, 0, 0]);
}

#[test]
fn cues_wait_and_attributes_take_their_own_time() {
    let rig = Rig::new(&song(
        "sdk.cue('A', { delay: 0.5, fade: 1, fades: { pan: 0.2 } }, () => { m.pan.set(270); m.dimmer.set(1) }),
  sdk.cue('B', { delay: 0.5, fade: 0.5 }, () => { m.dimmer.set(0) })",
        "layer: 'cues'",
    ).replace("const song", "const Mover = sdk.defineFixture({ name: 'M', manufacturer: 'T', shape: 'other', modes: { m: [{ name: 'p', attribute: 'pan' }, { name: 'd', attribute: 'dimmer' }] } } as any)
const m = fixture(Mover, { id: 'm', mode: 'm', universe: 1, address: 2 } as any) as any
const song"));
    // The mover takes the place of the last two dimmers.
    let main = std::fs::read_to_string(rig.path().join("src/main.ts")).unwrap();
    rig.save_file("src/main.ts", &main.replace("[1, 2, 3].map", "[1].map"));
    std::thread::sleep(Duration::from_millis(500));
    let session = rig.open();
    rig.wait("nothing", |values| values[1..] == [128, 0]);
    let start = std::time::Instant::now();
    rig.press(&session, "Go", true);
    rig.press(&session, "Go", false);
    let time_of = |what: &str, condition: fn([u8; 3]) -> bool, expected: f64| {
        rig.wait(what, condition);
        let time = start.elapsed().as_secs_f64();
        assert!((-0.05..0.25).contains(&(time - expected)), "{what}: {time}");
    };
    time_of("the start", |values| values[1..] != [128, 0], 0.5);
    time_of("the pan", |values| values[1] == 255, 0.7);
    time_of("the middle", |values| values[2] > 127, 1.0);
    time_of("the end", |values| values[2] == 255, 1.5);
    // It stays as it is until the delay is over.
    rig.press(&session, "Go", true);
    let packets = rig.watch(Duration::from_millis(400));
    assert!(packets.iter().all(|values| values[2] == 255), "{packets:?}");
    time_of("the fade out", |values| values[2] < 255, 2.0);
    time_of("nothing", |values| values[2] == 0, 2.5);
}

/// When the first value changed, in seconds since it first did.
fn changes(rig: &Rig, time: Duration) -> Vec<(u8, f64)> {
    let start = std::time::Instant::now();
    let mut changes: Vec<(u8, f64)> = Vec::new();
    while start.elapsed() < time {
        let value = rig.next()[0];
        if changes.last().is_none_or(|(last, _)| *last != value) {
            changes.push((value, start.elapsed().as_secs_f64()));
        }
    }
    changes
}

#[test]
fn cues_follow_after_some_time() {
    let rig = Rig::new(&song(
        "sdk.cue('A', { follow: 0.4 }, () => a.dimmer.set(0.2)),
  sdk.cue('B', { delay: 0.3, follow: 0.2 }, () => a.dimmer.set(0.4)),
  sdk.cue('C', () => a.dimmer.set(0.6))",
        "layer: 'cues'",
    ));
    let session = rig.open();
    rig.wait("nothing", |values| values[0] == 0);
    rig.press(&session, "Go", true);
    let changes = changes(&rig, Duration::from_secs(2));
    let values: Vec<_> = changes.iter().map(|(value, _)| *value).collect();
    assert!(values.ends_with(&[51, 102, 153]), "{changes:?}");
    // 0.4 seconds and then the delay.
    let changes = &changes[changes.len() - 3..];
    let first = changes[0].1;
    for ((_, time), expected) in changes[1..].iter().zip([0.7, 0.9]) {
        assert!((time - first - expected).abs() < 0.12, "{changes:?}");
    }
    rig.wait_for(&session, "At", ControlValue::Text("C".into()));
}

#[test]
fn cues_follow_on_the_beat() {
    let rig = Rig::new(&format!(
        "sdk.tempo.bpm = 120\nb.dimmer.set(sdk.square())\n{}",
        song(
            "sdk.cue('A', { follow: 'beat' }, () => a.dimmer.set(0.2)),
  sdk.cue('B', { follow: 'beat' }, () => a.dimmer.set(0.4)),
  sdk.cue('C', { fade: 0.6, follow: 'beat' }, () => c.dimmer.set(1)),
  sdk.cue('D', () => a.dimmer.set(0.8))",
            "layer: 'cues'",
        )
    ));
    let session = rig.open();
    // Between two beats.
    rig.wait("a beat", |values| values[1] == 255);
    rig.wait("half a beat", |values| values[1] == 0);
    rig.press(&session, "Go", true);
    let packets = rig.watch(Duration::from_secs(3));
    let mut beats = 0;
    let mut changes = Vec::new();
    for pair in packets.windows(2) {
        if pair[0][1] < pair[1][1] {
            beats += 1;
        }
        if pair[0][0] != pair[1][0] {
            // Exactly on a beat.
            changes.push((pair[1][0], beats, pair[0][1] < pair[1][1]));
        }
    }
    // The first is by hand, and may have been seen already. The fade takes more than a beat.
    changes.retain(|(value, ..)| *value != 51);
    assert_eq!(changes, [(102, 1, true), (204, 4, true)], "{packets:?}");
}

#[test]
fn people_can_play_even_if_the_code_hangs() {
    let rig = Rig::new(&song(
        "sdk.cue('A', { fade: 0.2 }, () => { a.dimmer.set(1); wave.start() }),
  sdk.cue('B', () => a.dimmer.set(0.2))",
        "layer: 'cues'",
    ).replace("const song", "const wave = sdk.effect('Wave', { target: b, attributes: { dimmer: sdk.sine({ from: 1, to: 1 }) } })\nconst song"));
    rig.save_file(
        "src/main.ts",
        &(std::fs::read_to_string(rig.path().join("src/main.ts")).unwrap()
            + "\nmain.cueStack(song, { at: [0, 2], size: [4, 2], key: 'Space' })
main.button('Hang', { at: [4, 0] }).onPress(() => Promise.resolve().then(() => { while (true); }))"),
    );
    std::thread::sleep(Duration::from_millis(500));
    let session = rig.open();
    rig.wait("nothing", |values| values == [0, 0, 0]);
    rig.press(&session, "Hang", true);
    let play = |json: &str| session.play(serde_json::from_str(json).unwrap());
    play(r#"{ "type": "go", "stack": "Song" }"#);
    rig.wait("the first cue", |values| values == [255, 255, 0]);
    let status = session.playback();
    let stack = &status.playback.stacks[0];
    assert_eq!(stack.current.as_deref(), Some("A"));
    assert_eq!(stack.next.as_deref(), Some("B"));
    play(r#"{ "type": "stopEffect", "name": "Wave" }"#);
    play(r#"{ "type": "goTo", "stack": "Song", "cue": "B" }"#);
    rig.wait("the second cue", |values| values == [51, 0, 0]);
    play(r#"{ "type": "back", "stack": "Song" }"#);
    play(r#"{ "type": "releaseStack", "stack": "Song", "fade": 0 }"#);
    rig.wait("nothing", |values| values[0] == 0);
}

#[test]
fn mistakes_are_reported() {
    for (code, expected) in [
        (
            "sdk.cueStack('x', { cues: [sdk.cue('1', () => a.pan.set(0))] })",
            "src/main.ts:3:53: TypeError: Cannot read properties of undefined (reading 'set')",
        ),
        (
            "sdk.cueStack('x', { cues: [sdk.cue('1'), sdk.cue('1')] })",
            "src/main.ts:3:5: Error: The cue stack 'x' has two cues named '1'",
        ),
        (
            "for (const i of [1, 2]) sdk.cueStack('x', { cues: [] })",
            "src/main.ts:3:29: Error: There is already a cue stack named 'x', at src/main.ts:3:29",
        ),
        (
            "sdk.cueStack('x', { cues: [], layer: 'nope' })",
            "src/main.ts:3:5: There is no layer 'nope'. Make one with layer('nope')",
        ),
        (
            "sdk.cueStack('x', { cues: [sdk.cue('1', () => a.dimmer.set(0, { layer: 'fx' }))] })",
            "src/main.ts:3:56: Error: A cue sets everything in the layer of its stack, so it cannot say which",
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
