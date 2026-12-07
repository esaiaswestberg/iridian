//! What the show hears, from sound that is generated. No device is used.

mod common;

use std::time::{Duration, Instant};

use common::Rig;
use iridian_audio::{
    input::{Simulated, simulate},
    player, wav,
};
use iridian_show::Session;

const RATE: f64 = 48_000.0;
const BPM: f64 = 128.0;
/// How long after the start there is the first beat, in seconds.
const FIRST: f64 = 0.2;

/// A drum on every beat.
fn drums(seconds: f64) -> Vec<f32> {
    let mut out = vec![0.0; (seconds * RATE) as usize];
    let beat = 60.0 / BPM;
    for i in 0..((seconds - FIRST) / beat) as usize {
        let first = ((FIRST + i as f64 * beat) * RATE) as usize;
        for (i, out) in out.iter_mut().skip(first).take(9600).enumerate() {
            let time = i as f64 / RATE;
            *out +=
                (0.8 * (time * 60.0 * std::f64::consts::TAU).sin() * (-time * 25.0).exp()) as f32;
        }
    }
    out
}

const CODE: &str = "const { audio, tempo } = sdk
tempo.source = 'audio'
a.dimmer.set(audio.bands.low)
let on = false
audio.onset.on(() => (on = !on))
b.dimmer.set(() => on ? 1 : 0)
c.dimmer.set(audio.bands.get(3)[2])";

/// Both the tempo and the beat have to be found, and the lights have to follow the drums.
fn check(rig: &Rig, session: &Session, beats: impl Fn(Instant) -> f64) {
    let start = Instant::now();
    while (session.playback().bpm - BPM).abs() > 1.0 {
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "{}",
            session.playback().bpm
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_secs(1));
    let mut off = Vec::new();
    rig.drain();
    let start = Instant::now();
    let (mut flashes, mut before) = (0, rig.next());
    let mut loud = [255, 0];
    while start.elapsed() < Duration::from_secs(4) {
        let values = rig.next();
        flashes += usize::from(values[1] != before[1]);
        loud = [loud[0].min(values[0]), loud[1].max(values[0])];
        // There is nothing as high as that.
        assert!(values[2] < 100, "{values:?}");
        before = values;
        let moment = session.playback();
        let beat = moment.beat - beats(Instant::now());
        off.push((beat - beat.round()) * 60.0 / BPM);
    }
    off.sort_by(f64::total_cmp);
    let usually = off[off.len() / 2];
    assert!(usually.abs() < 0.05, "{usually}");
    assert!((session.playback().bpm - BPM).abs() < 1.0);
    let expected = 4.0 * BPM / 60.0;
    assert!((flashes as f64 - expected).abs() < 2.0, "{flashes}");
    assert!(loud[0] < 200 && loud[1] > 215, "{loud:?}");
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn the_show_follows_an_audio_input() {
    let start = Instant::now() + Duration::from_secs(1);
    simulate(Simulated {
        start,
        rate: RATE,
        channels: 1,
        samples: drums(20.0).into(),
    });
    let rig = Rig::new(CODE);
    let session = rig.open();
    check(&rig, &session, |at| {
        (at.saturating_duration_since(start).as_secs_f64() - FIRST) / 60.0 * BPM
    });
    // When there is nothing any more, the beat goes on.
    std::thread::sleep((start + Duration::from_secs(21)).saturating_duration_since(Instant::now()));
    rig.wait("silence", |values| values[0] == 0);
    let before = session.playback();
    std::thread::sleep(Duration::from_secs(2));
    let after = session.playback();
    let passed = (after.beat - before.beat) / (after.time - before.time).as_secs_f64() * 60.0;
    assert!((passed - BPM).abs() < 3.0, "{passed}");
}

#[test]
fn the_show_follows_what_it_plays() {
    let output = player::simulate();
    // Otherwise, it would be used.
    simulate(Simulated {
        start: Instant::now(),
        rate: RATE,
        channels: 1,
        samples: [].into(),
    });
    let rig = Rig::new(CODE);
    let samples: Vec<_> = drums(20.0).into_iter().map(|x| [x; 2]).collect();
    wav::write(&rig.path().join("drums.wav"), RATE as u32, &samples).unwrap();
    rig.save(&format!(
        "{CODE}\nsdk.track('drums.wav'); sdk.transport.source = 'audio'; sdk.transport.play()"
    ));
    std::thread::sleep(Duration::from_millis(500));
    let session = rig.open();
    check(&rig, &session, |at| {
        let heard = output.heard.lock().unwrap();
        // Where the sound starts.
        let sounds = |(_, block): &&player::Sound| block.iter().any(|[x, _]| x.abs() > 0.02);
        match heard.iter().find(sounds) {
            Some((start, block)) => {
                let first = block.iter().position(|[x, _]| x.abs() > 0.02).unwrap_or(0);
                let first = *start + Duration::from_secs_f64(first as f64 / RATE);
                at.saturating_duration_since(first).as_secs_f64() / 60.0 * BPM
            }
            None => 0.0,
        }
    });
}
