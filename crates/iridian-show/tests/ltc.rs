//! LTC, from sound that is generated. No device is listened to.

mod common;

use std::time::{Duration, Instant};

use common::{CI_TRIES, Rig, STEPS};
use iridian_audio::{
    input::{Simulated, simulate},
    ltc::generate,
};
use iridian_core::{
    timecode::{Timecode, TimecodeRate},
    transport::ClockSignal,
};

const RATE: f64 = 48_000.0;

/// Plays timecode that starts at 10 s, on the second channel. What the first has must not matter.
fn play(rate: TimecodeRate, seconds: f64, change: impl Fn(&mut [f32])) -> Instant {
    let from = Timecode::new(rate, 0, 0, 10, 0).unwrap();
    let (mut samples, _) = generate(RATE, from, seconds, 1.0);
    change(&mut samples);
    let start = Instant::now() + Duration::from_secs(1);
    let hum = |i: usize| (i as f32 * 0.01).sin();
    simulate(Simulated {
        start,
        rate: RATE,
        channels: 2,
        samples: samples
            .iter()
            .enumerate()
            .flat_map(|(i, x)| [hum(i), *x])
            .collect(),
    });
    start
}

fn rig() -> Rig {
    let code = format!(
        "{STEPS}
sdk.transport.source = 'ltc'
b.dimmer.set(() => sdk.transport.playing.value ? 1 : 0)"
    );
    Rig::with_manifest(
        &code,
        r#", "inputs": { "timecode": { "ltc": { "channel": 2 } } }"#,
    )
}

fn check(rate: TimecodeRate) {
    let rig = rig();
    let start = play(rate, 5.0 * f64::from(CI_TRIES), |_| {});
    let _session = rig.open();
    rig.wait("to follow", |values| values[1] > 0);
    let first = Timecode::new(rate, 0, 0, 10, 0).unwrap().position();
    let now = |at: Instant| at.saturating_duration_since(start).as_secs_f64() + first;
    rig.check_steps(Duration::from_secs(4), 1.0 / rate.fps(), now);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn at_24_frames_per_second_it_is_followed() {
    check(TimecodeRate::F24);
}

#[test]
fn at_25_frames_per_second_it_is_followed() {
    check(TimecodeRate::F25);
}

#[test]
fn at_2997_frames_per_second_it_is_followed() {
    check(TimecodeRate::F2997Drop);
}

#[test]
fn at_30_frames_per_second_it_is_followed() {
    check(TimecodeRate::F30);
}

#[test]
fn it_runs_on_through_dropouts_and_then_holds() {
    let rig = rig();
    // After 3 s, it is silent for 0.6 s. After 6 s, it is not there any more.
    let start = play(TimecodeRate::F25, 12.0, |samples| {
        samples[144_000..172_800].fill(0.0);
        samples[288_000..].fill(0.0);
    });
    let session = rig.open();
    rig.wait("to follow", |values| values[1] > 0);
    let mut freewheeled = false;
    let mut errors = Vec::new();
    while start.elapsed() < Duration::from_millis(6800) {
        let transport = session.playback().transport.clone();
        let expected = start.elapsed().as_secs_f64() + 10.0;
        errors.push(transport.position - expected);
        assert!(transport.playing, "{transport:?}");
        freewheeled |=
            start.elapsed() < Duration::from_secs(4) && transport.signal == ClockSignal::Freewheel;
        std::thread::sleep(Duration::from_millis(10));
    }
    // Those that are far off only because this test does not get to run are rare.
    let off = errors.iter().filter(|error| error.abs() > 0.04).count();
    assert!(off * 10 <= errors.len(), "{errors:?}");
    assert!(freewheeled);
    rig.wait("to hold", |values| values[1] == 0);
    let held = session.playback().transport.position;
    assert!((held - 17.0).abs() < 0.08, "{held}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(session.playback().transport.position, held);
}
