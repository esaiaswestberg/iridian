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
