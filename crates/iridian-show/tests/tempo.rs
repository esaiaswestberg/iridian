//! The tempo. What is sent goes to loopback.

mod common;

use std::time::{Duration, Instant};

use common::Rig;
use iridian_core::control::ControlValue;

/// How long each value of the first channel lasts, in packets.
fn lengths(packets: &[[u8; 3]]) -> Vec<(u8, usize)> {
    let runs = packets.chunk_by(|a, b| a[0] == b[0]);
    runs.map(|run| (run[0][0], run.len())).collect()
}

#[test]
fn beats_and_bars_are_in_time() {
    let rig = Rig::new(
        "const { tempo } = sdk
tempo.bpm = 240
tempo.onBeat(({ beat }) => a.dimmer.set(beat / 255))
tempo.onBar(({ bar }) => b.dimmer.set(bar / 255))
c.dimmer.set(({ beat }) => (Math.floor(beat) % 4 + 1) / 255)",
    );
    let _session = rig.open();
    rig.wait("a bar", |values| values[1] > 0 && values[0] == 1);
    let packets = rig.watch(Duration::from_secs(3));
    let lengths = lengths(&packets);
    // A quarter of a second each, which is 11 packets. A busy machine skips some.
    let mut middle: Vec<_> = lengths[1..lengths.len() - 1].iter().map(|l| l.1).collect();
    middle.sort_unstable();
    assert!(middle.iter().all(|length| *length <= 13), "{lengths:?}");
    let median = middle[middle.len() / 2];
    assert!((10..=12).contains(&median), "{lengths:?}");
    for pair in lengths.windows(2) {
        assert_eq!(pair[1].0, pair[0].0 % 4 + 1, "{lengths:?}");
    }
    let mut wrong = 0;
    for pair in packets.windows(2) {
        let bar = pair[1][1] - pair[0][1];
        assert_eq!(bar, u8::from(pair[1][0] == 1 && pair[0][0] == 4));
        wrong += usize::from(pair[1][0] != pair[1][2]);
    }
    assert_eq!(wrong, 0, "handlers and functions see the same beat");
}

#[test]
fn a_tempo_that_was_tapped_survives_until_the_code_says_otherwise() {
    let code = "const { tempo } = sdk
const main = surface('Main')
const tap = main.button('Tap', { at: [0, 0], mode: 'trigger' })
const speed = main.fader('Speed', { at: [1, 0], range: [60, 240], default: 60 })
const slow = main.button('Slow', { at: [2, 0], mode: 'trigger' })
const shown = main.fader('Shown', { at: [3, 0], range: [0, 999], persist: false })
tempo.bpm = 100
tap.onPress(() => tempo.tap())
slow.onPress(() => { tempo.bpm = 50 })
onChange(speed, () => { tempo.bpm = speed })
onChange(tempo, (bpm) => { shown.value = bpm; console.log('tempo', Math.round(bpm)) })
a.dimmer.set(({ beat }) => beat / 255)
b.dimmer.set(() => tempo.bpm / 255)";
    let rig = Rig::new(code);
    let session = rig.open();
    rig.wait("the first tempo", |values| values[1] == 100);

    let start = Instant::now();
    for i in 0..5 {
        let at = Duration::from_millis(400 * i);
        std::thread::sleep(at.saturating_sub(start.elapsed()));
        rig.press(&session, "Tap", true);
    }
    // A busy machine is not good at tapping.
    rig.wait("the tapped tempo", |values| {
        values[1].abs_diff(150) <= 50 && values[1] != 100
    });
    let tapped = rig.watch(Duration::from_millis(500));
    let tapped = tapped.last().unwrap()[1];

    // Saving changes nothing, and the beat goes on.
    rig.save(&format!("{code}\nc.dimmer.set(1)"));
    let mut beat = rig.next()[0];
    rig.wait("the new code", |values| {
        assert_eq!(values[1], tapped);
        values[2] == 255
    });
    for values in rig.watch(Duration::from_millis(500)) {
        assert_eq!(values[1], tapped);
        assert!(values[0].wrapping_sub(beat) < 10, "{values:?}, {beat}");
        beat = values[0];
    }
    rig.save(&code.replace("tempo.bpm = 100", "tempo.bpm = 90"));
    rig.wait("the tempo in the code", |values| values[1] == 90);

    rig.press(&session, "Slow", true);
    rig.wait("a tempo in a handler", |values| values[1] == 50);
    rig.set(&session, "Speed", ControlValue::Number(200.0));
    rig.wait("a fader", |values| values[1] == 200);
    rig.set(&session, "Speed", ControlValue::Number(220.0));
    rig.wait("a fader that moves", |values| values[1] == 220);
    rig.wait_for(&session, "Shown", ControlValue::Number(220.0));
    let shown: Vec<_> = rig.messages(iridian_script::LogLevel::Info);
    let shown: Vec<_> = shown
        .iter()
        .filter_map(|m| m.split("tempo ").nth(1))
        .collect();
    assert!(shown.ends_with(&["50", "200", "220"]), "{shown:?}");
}
