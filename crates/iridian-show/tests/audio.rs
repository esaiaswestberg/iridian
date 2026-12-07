//! Audio as the clock. Nothing is really played.

mod common;

use std::{
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};

use common::{Rig, STEPS};
use iridian_audio::{
    file::Stereo,
    player::{SimulatedOutput, simulate},
    wav,
};
use iridian_core::{playback::PlaybackCommand, transport::TimeInput};
use iridian_show::Session;

const RATE: f64 = 48_000.0;

/// Sound that says where it is: a sample for every sample, and one for every 10 ms.
fn sound(i: u64, number: u64) -> Stereo {
    let within = (i % 480) as f32 / 480.0;
    let blocks = (i / 480 + number * 1000) as f32 / 10_000.0;
    [within, blocks + 0.01]
}

/// The song and the sample of it that sounds like this. Nothing if there is silence.
fn place([within, blocks]: Stereo) -> Option<(u64, u64)> {
    if blocks < 0.005 {
        return None;
    }
    let block = ((blocks - 0.01) * 10_000.0).round() as u64;
    let sample = (within * 480.0).round() as u64;
    Some((block / 1000, block % 1000 * 480 + sample))
}

/// Two songs of 10 s, one at 0 and one at 12 s.
fn rig(more: &str) -> (Rig, SimulatedOutput) {
    let output = simulate();
    let rig = Rig::new(
        "sdk.track('one.wav'); sdk.track('two.wav', { start: 12 }); sdk.transport.source = 'audio'",
    );
    for (number, name) in ["one.wav", "two.wav"].into_iter().enumerate() {
        let samples: Vec<_> = (0..480_000).map(|i| sound(i, number as u64)).collect();
        wav::write(&rig.path().join(name), 48_000, &samples).unwrap();
    }
    rig.save(&code(more));
    std::thread::sleep(Duration::from_millis(500));
    (rig, output)
}

fn code(more: &str) -> String {
    format!(
        "{STEPS}
sdk.track('one.wav'); sdk.track('two.wav', {{ start: 12 }}); sdk.transport.source = 'audio'
{more}"
    )
}

/// The position that is heard at a time, in seconds.
fn heard(output: &SimulatedOutput, at: Instant) -> Option<f64> {
    let heard = output.heard.lock().unwrap();
    let (start, block) = heard.iter().rev().find(|(start, _)| *start <= at)?;
    let sample = (at.duration_since(*start).as_secs_f64() * RATE) as usize;
    // On a slow computer, the device may not have got to the next one yet.
    let late = sample.saturating_sub(block.len() - 1);
    let (song, sample) = place(block[sample - late])?;
    Some(song as f64 * 12.0 + (sample as usize + late) as f64 / RATE)
}

/// All that was heard, in order. No sample may be missing or come twice until there is silence.
fn check_sound(output: &SimulatedOutput) -> Vec<(u64, u64)> {
    let heard = output.heard.lock().unwrap();
    let places: Vec<_> = heard
        .iter()
        .flat_map(|(_, block)| block)
        .map(|x| place(*x))
        .collect();
    let mut starts = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| places[i]);
        match (before, place) {
            (None, Some(place)) => starts.push(*place),
            (Some((song, sample)), Some(next)) if *next != (song, sample + 1) => {
                // It fades out.
                let end = &places[i..(i + 256).min(places.len())];
                let sound = end.iter().flatten().count();
                assert!(sound < 256 || places.len() < i + 256, "{before:?} {next:?}");
            }
            _ => {}
        }
    }
    starts
}

fn seek(session: &Session, to: f64) {
    session.play(PlaybackCommand::TransportSeek {
        to: TimeInput::Seconds(to),
        initial: false,
    });
}

const PLAY: PlaybackCommand = PlaybackCommand::TransportPlay { initial: false };
const PAUSE: PlaybackCommand = PlaybackCommand::TransportPause { initial: false };

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The transport has to be where the sound is.
fn check_position(session: &Session, output: &SimulatedOutput) {
    let mut ahead = Vec::new();
    for _ in 0..50 {
        let position = session.playback().transport.position;
        if let Some(heard) = heard(output, Instant::now()) {
            ahead.push(position - heard);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // It is that of the next frame. Others are only because this test does not get to run.
    let off = ahead
        .iter()
        .filter(|ahead| !(-0.01..0.035).contains(*ahead));
    assert!(off.count() * 5 <= ahead.len(), "{ahead:?}");
}

#[test]
fn the_transport_follows_what_is_heard() {
    let (rig, output) = rig("sdk.transport.play()");
    let session = rig.open();
    wait_until("sound", || heard(&output, Instant::now()).is_some());
    let position = |at| heard(&output, at).unwrap();
    rig.check_steps(Duration::from_secs(5), 0.025, position);
    check_position(&session, &output);
    // All of it has been heard, from the start on.
    assert_eq!(check_sound(&output), [(0, 0)]);
    // The other song is next, and is heard at its time.
    seek(&session, 11.5);
    wait_until("the other song", || {
        heard(&output, Instant::now()).is_some_and(|position| position > 12.0)
    });
    check_position(&session, &output);
    assert_eq!(check_sound(&output)[1..], [(1, 0)]);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn it_can_be_paused_and_go_anywhere() {
    let (rig, output) = rig("");
    let session = rig.open();
    rig.wait("the code", |_| session.show().tracks.tracks.len() == 2);
    std::thread::sleep(Duration::from_millis(500));
    assert!(heard(&output, Instant::now()).is_none());
    session.play(PLAY);
    wait_until("sound", || heard(&output, Instant::now()).is_some());
    check_position(&session, &output);
    session.play(PAUSE);
    wait_until("silence", || heard(&output, Instant::now()).is_none());
    let paused = session.playback().transport.position;
    std::thread::sleep(Duration::from_millis(300));
    // The last sound may have been a tiny bit later than expected.
    assert!((session.playback().transport.position - paused).abs() < 0.001);
    for to in [5.0, 2.5, 14.0] {
        seek(&session, to);
        session.play(PLAY);
        wait_until("sound", || heard(&output, Instant::now()).is_some());
        check_position(&session, &output);
        session.play(PAUSE);
        wait_until("silence", || heard(&output, Instant::now()).is_none());
    }
    let sample = |seconds: f64| (seconds * RATE) as u64;
    let starts = [(0, 0), (0, sample(5.0)), (0, sample(2.5)), (1, sample(2.0))];
    assert_eq!(check_sound(&output), starts);
    // While it plays, too.
    session.play(PLAY);
    seek(&session, 3.0);
    wait_until("sound", || {
        heard(&output, Instant::now()).is_some_and(|p| p < 4.0)
    });
    seek(&session, 7.0);
    wait_until("sound", || {
        heard(&output, Instant::now()).is_some_and(|p| p > 6.0)
    });
    check_position(&session, &output);
}

#[test]
fn saving_does_not_interrupt_it() {
    let (rig, output) = rig("sdk.transport.play()");
    let session = rig.open();
    wait_until("sound", || heard(&output, Instant::now()).is_some());
    rig.save(&code("b.dimmer.set(1)"));
    rig.wait("the new code", |values| values[1] == 255);
    check_position(&session, &output);
    assert_eq!(check_sound(&output), [(0, 0)]);
}

#[test]
fn the_show_goes_on_if_it_is_unplugged() {
    let (rig, output) = rig("sdk.transport.play()");
    let session = rig.open();
    wait_until("sound", || heard(&output, Instant::now()).is_some());
    std::thread::sleep(Duration::from_secs(1));
    let at = Instant::now();
    let origin = at - Duration::from_secs_f64(heard(&output, at).unwrap());
    output.unplugged.store(true, SeqCst);
    rig.check_steps(Duration::from_secs(3), 0.03, |at| {
        at.duration_since(origin).as_secs_f64()
    });
    assert_eq!(rig.errors(), ["Audio cannot be played: it is unplugged"]);
    output.unplugged.store(false, SeqCst);
    let was = output.heard.lock().unwrap().len();
    wait_until("sound", || heard(&output, Instant::now()).is_some());
    // It joins in, and nothing jumps.
    rig.check_steps(Duration::from_secs(2), 0.03, |at| {
        at.duration_since(origin).as_secs_f64()
    });
    check_position(&session, &output);
    output.heard.lock().unwrap().drain(..was);
    assert_eq!(check_sound(&output).len(), 1);
}

#[test]
fn without_a_device_the_show_goes_on() {
    let (rig, output) = rig("");
    output.unplugged.store(true, SeqCst);
    let session = rig.open();
    rig.wait("the code", |_| !rig.errors().is_empty());
    session.play(PLAY);
    let start = Instant::now();
    wait_until("the transport", || {
        session.playback().transport.position > 0.0
    });
    assert!(start.elapsed() < Duration::from_millis(200));
}
