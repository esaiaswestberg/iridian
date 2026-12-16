//! What happens at which time. What is sent goes to loopback.

mod common;

use std::time::{Duration, Instant};

use common::Rig;
use iridian_core::{UniverseId, playback::PlaybackCommand, transport::TimeInput};
use iridian_script::LogLevel;
use iridian_show::{Session, offline};

/// What is sent in each frame of the first seconds, if the code plays from 0. The second value is when,
/// in seconds.
fn frames(code: &str, seconds: f64) -> Vec<(f64, [u8; 3])> {
    frames_of(&Rig::new(code), seconds)
}

fn frames_of(rig: &Rig, seconds: f64) -> Vec<(f64, [u8; 3])> {
    let recording = offline::record(rig.path(), Duration::from_secs_f64(seconds), |entry| {
        assert!(entry.level < LogLevel::Error, "{entry:?}");
    });
    let recording = recording.unwrap();
    let frames = recording.frames.iter().enumerate().map(|(i, frame)| {
        let universe = UniverseId::new(1).unwrap();
        let universe = frame.universes.iter().find(|other| other.id == universe);
        let slots = universe.map_or([0; 3], |universe| universe.slots[..3].try_into().unwrap());
        (i as f64 / recording.frame_rate, slots)
    });
    frames.collect()
}

/// What is sent in the frame after a time.
#[track_caller]
fn after(frames: &[(f64, [u8; 3])], time: f64) -> [u8; 3] {
    let mut frames = frames.iter();
    frames.find(|(t, _)| *t > time + 1e-6).expect("too short").1
}

const STACK: &str = "const song = sdk.cueStack('Song', { cues: [
  sdk.cue('A', { fade: 1 }, () => a.dimmer.set(1)),
  sdk.cue('B', { fade: 1 }, () => a.dimmer.set(0.2)),
  sdk.cue('C', { fade: 1, follow: 1 }, () => b.dimmer.set(1)),
  sdk.cue('D', () => c.dimmer.set(1)),
] })
const { at, between, transport } = sdk
";

#[test]
fn events_happen_exactly_on_time() {
    // The first frame that is not before it has it. Fades start at the time itself, not at the frame.
    let code = format!(
        "{STACK}
transport.play()
at('00:00:00:20', () => song.go())
at(2.01, () => song.goTo('D'))"
    );
    let frames = frames(&code, 2.5);
    assert_eq!(after(&frames, 0.79), [0, 0, 0]);
    let (time, values) = frames.iter().find(|(_, values)| values[0] > 0).unwrap();
    let expected = ((time - 0.8) * 255.0).round();
    assert!(
        (f64::from(values[0]) - expected).abs() <= 1.0,
        "{time} {values:?}"
    );
    assert_eq!(after(&frames, 1.81), [255, 0, 0]);
    assert_eq!(after(&frames, 2.02 + 0.01)[2], 255);
    let first = frames.iter().find(|(_, values)| values[2] > 0).unwrap().0;
    assert!((2.01..2.04).contains(&first), "{first}");
}

#[test]
fn values_are_only_set_in_between() {
    let code = format!(
        "{STACK}
transport.play()
const wave = sdk.effect('Wave', {{ target: c, attributes: {{ dimmer: 0.6 }} }})
b.dimmer.set(0.2)
sdk.layer('override', {{ priority: 900 }})
between(0, 0.5, () => a.dimmer.set(1))
between('00:00:01:00', 2, () => {{
  a.dimmer.set(() => 0.4)
  b.dimmer.set(0.8, {{ layer: 'override' }})
  wave.start()
}})
at(0, () => {{}})"
    );
    let frames = frames(&code, 2.5);
    assert_eq!(after(&frames, 0.1), [255, 51, 0]);
    assert_eq!(after(&frames, 0.5), [0, 51, 0]);
    assert_eq!(after(&frames, 0.96 - 0.02), [0, 51, 0]);
    assert_eq!(after(&frames, 1.0), [102, 204, 153]);
    assert_eq!(after(&frames, 1.9), [102, 204, 153]);
    assert_eq!(after(&frames, 2.0), [0, 51, 0]);
}

#[test]
fn going_somewhere_else_is_as_if_it_had_been_played() {
    let events = "
const wave = sdk.effect('Wave', { target: c, attributes: { dimmer: 0.6 }, fadeIn: 2 })
at(10, () => song.go())
at(20, () => song.go())
at(25, () => wave.start())
at(30, () => song.go())
at(40, () => wave.stop())
at(50, () => song.release())
at(60, () => sdk.releaseAll(), { chase: false })
between(70, 80, () => a.dimmer.set(1))
between(90, 100, () => a.dimmer.set(1), { chase: false })";
    let rig = Rig::new("");
    // Where it goes, and what is sent there.
    for (to, expected) in [
        (9.0, [0, 0, 0]),
        (10.0, [0, 0, 0]),
        (10.5, [128, 0, 0]),
        (15.0, [255, 0, 0]),
        (20.5, [153, 0, 0]),
        (24.0, [51, 0, 0]),
        (26.0, [51, 0, 77]),
        (29.0, [51, 0, 153]),
        (30.5, [51, 128, 153]),
        // It followed by itself.
        (32.5, [51, 255, 255]),
        (45.0, [51, 255, 255]),
        (55.0, [0, 0, 0]),
        (75.0, [255, 0, 0]),
        (85.0, [0, 0, 0]),
        (95.0, [0, 0, 0]),
    ] {
        let code = format!("{STACK}{events}\ntransport.seek({to})");
        rig.save(&code);
        let frames = frames_of(&rig, 0.0);
        let values = frames.last().unwrap().1;
        let off = values.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 2);
        assert!(!off, "{to}: {values:?}, {expected:?}");
    }
}

#[test]
fn what_goes_on_after_that_is_on_time() {
    let code = format!(
        "{STACK}
at(30, () => song.goTo('C'))
at(31, () => a.dimmer.set(1))
transport.seek(31)
transport.play()"
    );
    let frames = frames(&code, 1.5);
    // It went on from C to D by itself after 2 seconds.
    assert_eq!(after(&frames, 0.9)[2], 0);
    assert_eq!(after(&frames, 1.05)[2], 255);
    // What code does happens once it plays.
    assert_eq!(after(&frames, 0.1)[0], 255);
}

fn seek(to: f64) -> PlaybackCommand {
    PlaybackCommand::TransportSeek {
        to: TimeInput::Seconds(to),
        initial: false,
    }
}

const PLAY: PlaybackCommand = PlaybackCommand::TransportPlay { initial: false };

#[track_caller]
fn look(rig: &Rig, session: &Session, command: PlaybackCommand, expected: [u8; 3]) {
    session.play(command.clone());
    rig.wait(&format!("{command:?}"), |values| values == expected);
}

#[test]
fn saving_does_not_make_anything_happen_again() {
    let code = format!(
        "{STACK}
at(10, () => song.go())
at(20, () => {{ console.log('Now'); song.go() }})
between(15, 18, () => c.dimmer.set(1))
between(40, 50, () => c.dimmer.set(0.2))"
    );
    let rig = Rig::new(&code);
    let session = rig.open();
    rig.wait("the code", |_| {
        !session.playback().playback.stacks.is_empty()
    });
    look(&rig, &session, seek(12.0), [255, 0, 0]);
    look(&rig, &session, seek(16.0), [255, 0, 255]);
    // Moves on from there by hand.
    look(
        &rig,
        &session,
        PlaybackCommand::Go {
            stack: "Song".into(),
            initial: false,
        },
        [51, 0, 255],
    );
    rig.save(&format!("{code}\nb.dimmer.set(0.4)"));
    rig.wait("the new code", |values| {
        assert!(values[0] == 51 && values[2] == 255, "{values:?}");
        values[1] == 102
    });
    // Released, and it stays so until it goes somewhere else.
    look(
        &rig,
        &session,
        PlaybackCommand::ReleaseAll { fade: 0.0 },
        [0, 102, 0],
    );
    rig.save(&code);
    rig.wait("the first code", |values| {
        assert_eq!(values[2], 0);
        values[1] == 0
    });
    look(&rig, &session, seek(17.0), [255, 0, 255]);

    // Code is called while it plays, and only then.
    look(&rig, &session, seek(21.0), [102 / 2, 0, 0]);
    let calls = || {
        let messages = rig.messages(LogLevel::Info);
        messages.iter().filter(|text| text.ends_with("Now")).count()
    };
    assert_eq!(calls(), 0);
    session.play(seek(19.9));
    session.play(PLAY);
    rig.wait("the event", |values| values[0] == 51);
    wait("the code", || calls() == 1);
    assert_eq!(rig.errors(), [""; 0]);
}

#[test]
fn the_rest_works_whatever_the_code_does() {
    let code = format!(
        "{STACK}
at(10, () => song.go())
at(10.5, () => {{ for (;;); }})
at(11.5, () => song.go())
surface('Main').button('Hang', {{ at: [0, 0], mode: 'trigger' }}).onPress(() => {{ for (;;); }})"
    );
    let rig = Rig::new(&code);
    let session = rig.open();
    // What never ends is found out when the code is loaded.
    wait("the error", || !rig.errors().is_empty());

    rig.save(&code.replace("at(10.5, () => { for (;;); })", ""));
    rig.wait("the code", |_| {
        !session.playback().playback.stacks.is_empty()
    });
    session.play(seek(9.9));
    rig.press(&session, "Hang", true);
    session.play(PLAY);
    rig.wait("the first cue", |values| values[0] == 255);
    rig.wait("the second cue", |values| values[0] == 51);
    session.set_blackout(true);
    rig.wait("the blackout", |values| values == [0, 0, 0]);
}

#[track_caller]
fn wait(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn mistakes_are_reported_where_they_are() {
    for (code, expected) in [
        ("sdk.at('00:00:10:25', () => {})", "There is no timecode"),
        ("sdk.between(2, 1, () => {})", "has to end after it starts"),
        ("sdk.at('soon', () => {})", "'soon' is not a timecode"),
        (
            "sdk.between(1, 2, () => a.dimmer.release())",
            "cannot release",
        ),
        ("sdk.at({ bar: 2 }, () => {})", "Bars need a tempo map"),
        (
            "sdk.at(sdk.transport.markers.end, () => {})",
            "no marker 'end'",
        ),
        (
            "sdk.transport.tempoMap([{ at: 2, bpm: 60 }, { at: 1, bpm: 60 }])",
            "have to be in order",
        ),
        ("sdk.at(1, () => { throw new Error('Oops') })", "Oops"),
    ] {
        let rig = Rig::new(code);
        let _session = rig.open();
        wait("an error", || !rig.errors().is_empty());
        let errors = rig.errors();
        assert!(errors[0].contains(expected), "{errors:?}");
        assert!(errors[0].contains("main.ts:3"), "{errors:?}");
    }
}

#[test]
fn bars_and_markers_are_points_in_time() {
    let code = "
const { at, transport, tempo } = sdk
tempo.source = 'timeline'
tempo.beatsPerBar = 3
at(transport.markers.late, () => b.dimmer.set(1))
at({ bar: 2, beat: 2 }, () => a.dimmer.set(() => tempo.bpm / 255))
transport.tempoMap([{ at: transport.markers.start, bpm: 120 }, { at: { bar: 3 }, bpm: 60 }])
transport.marker('late', { bar: 3, beat: 1.5 })
transport.marker('start', 0.5)
c.dimmer.set(() => tempo.beat / 255)
transport.play()";
    let frames = frames(code, 4.5);
    // The code is called in the frame after that.
    assert_eq!(after(&frames, 2.45)[0], 0);
    assert_eq!(after(&frames, 2.55)[0], 120);
    assert_eq!(after(&frames, 3.9)[0], 60);
    assert_eq!(after(&frames, 3.95)[1], 0);
    assert_eq!(after(&frames, 4.05)[1], 255);
    assert_eq!(after(&frames, 1.6)[2], 2);
    assert_eq!(after(&frames, 4.4)[2], 7);
    // Wherever it goes.
    let seek = code.replace("transport.play()", "transport.seek({ bar: 3, beat: 3 })");
    let playing = format!("{seek}\ntransport.play()");
    let frames = self::frames(&playing, 0.2);
    assert_eq!(after(&frames, 0.1)[2], 8);
}

/// What a show would be like at a time, without playing up to it: what the timeline did before it
/// is chased, and fades are part of the way, as after a seek in the app.
#[test]
fn a_show_can_be_seen_at_a_time_offline() {
    let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/timecoded-show");
    let mut errors = Vec::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut run = offline::Offline::start(
        std::path::Path::new(project),
        std::sync::Arc::new(|_, _| None),
        move |entry| drop(tx.send(entry)),
    )
    .unwrap();
    // Its transport follows audio, which there is none of here.
    let verse: TimeInput =
        serde_json::from_str(r#"{ "song": "assets/song.flac", "section": "verse" }"#).unwrap();
    let verse = verse.resolve(&run.show().time).unwrap();
    assert_eq!(verse, 16.0);
    run.play_from(verse + 0.5, None).unwrap();
    run.play_until(verse + 0.5).unwrap();
    let moment = run.moment();
    let song = &moment.playback.stacks[0];
    assert_eq!(song.current.as_deref(), Some("Verse"));
    // A fade of a second, half way.
    assert!((song.progress - 0.5).abs() < 0.1, "{}", song.progress);
    assert!(moment.transport.playing);
    let sent = run.sent();
    assert!(!sent.attributes.is_empty());

    // Sway starts at bar 13, which the chase did not have to cross.
    run.play_from(25.0, None).unwrap();
    run.play_until(25.0).unwrap();
    let moment = run.moment();
    let sway = moment.playback.effects.iter().find(|e| &*e.name == "Sway");
    assert!(sway.is_some_and(|sway| sway.running));
    errors.extend(rx.try_iter().filter(|e| e.level >= LogLevel::Error));
    assert!(errors.is_empty(), "{errors:?}");
}
