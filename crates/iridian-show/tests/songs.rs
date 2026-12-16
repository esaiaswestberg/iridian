//! Songs on the timeline, with their bars, sections, levels and hits from their analyses. What is sent
//! goes to loopback.

mod common;

use std::{fs, time::Duration};

use common::Rig;
use iridian_core::UniverseId;
use iridian_script::LogLevel;
use iridian_show::offline;

/// Bar 1 is 1 s into the song, at 120 BPM: 2 s a bar. Bar 3 is cut short by an edit, after which bar 4
/// starts at 6.5 s at 60 BPM. The chorus is bar 3, and the outro starts at 7 s.
const ANALYSIS: &str = r#"{
  "version": 1,
  "duration": 10,
  "tempo": [{ "at": 1, "bpm": 120, "bar": 1 }, { "at": 6.5, "bpm": 60, "bar": 4 }],
  "sections": [
    { "at": 0, "kind": "intro" },
    { "bar": 3, "kind": "chorus", "name": "Hook" },
    { "at": 7, "kind": "outro" }
  ],
  "levels": { "rate": 10, "curves": { "mix": [VALUES] } },
  "hits": { "kick": [2, 4] }
}"#;

/// A song whose mix goes from 0 to 1 over its 10 s.
fn rig(code: &str) -> Rig {
    let rig = Rig::new(code);
    let values: Vec<String> = (0..100)
        .map(|i| format!("{}", f64::from(i) / 100.0))
        .collect();
    fs::create_dir(rig.path().join("assets")).unwrap();
    rig.save_file(
        "assets/song.analysis.json",
        &ANALYSIS.replace("VALUES", &values.join(", ")),
    );
    rig
}

/// What is sent in each frame, if the code plays from 0, and when.
fn frames(rig: &Rig, seconds: f64) -> Vec<(f64, [u8; 3])> {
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

#[test]
fn bars_and_sections_are_points_in_the_song() {
    // The song starts 1 s into the timeline.
    let rig = rig("
const { song, bar, section, at, transport } = sdk
const tune = song('assets/song.wav', { start: 1 })
tune.at(bar(2), () => a.dimmer.set(0.5))
tune.at(bar(4, 2), () => a.dimmer.set(1))
tune.during(section('chorus'), () => b.dimmer.set(1))
at(tune.section('outro'), () => c.dimmer.set(1))
transport.play()");
    let frames = frames(&rig, 9.0);
    // Bar 2 is 3 s into the song, 4 s into the timeline.
    assert_eq!(after(&frames, 3.95)[0], 0);
    assert_eq!(after(&frames, 4.05)[0], 128);
    // Beat 2 of bar 4, after the edit: 7.5 s into the song.
    assert_eq!(after(&frames, 8.45)[0], 128);
    assert_eq!(after(&frames, 8.55)[0], 255);
    // The chorus, bar 3, is from 5 s into the song until the outro at 7 s.
    assert_eq!(after(&frames, 5.95)[1], 0);
    assert_eq!(after(&frames, 6.05)[1], 255);
    assert_eq!(after(&frames, 7.95)[1], 255);
    assert_eq!(after(&frames, 8.05)[1], 0);
    assert_eq!(after(&frames, 7.95)[2], 0);
    assert_eq!(after(&frames, 8.05)[2], 255);
}

#[test]
fn levels_and_hits_follow_the_transport() {
    let rig = rig("
const { song, transport } = sdk
const tune = song('assets/song.wav', { start: 1 })
const kicks = tune.hits('kick')
a.dimmer.set(() => tune.level('mix'))
b.dimmer.set(() => kicks.flash(0.5))
c.dimmer.set(() => kicks.count() / 255)
transport.play()");
    let frames = frames(&rig, 6.0);
    // Before the song, and as it plays.
    assert_eq!(after(&frames, 0.5)[0], 0);
    let level = after(&frames, 4.0)[0];
    assert!((74..=80).contains(&level), "{level}");
    // The kicks are 2 s and 4 s into the song.
    assert_eq!(after(&frames, 2.9)[1], 0);
    assert!(after(&frames, 3.0)[1] > 200);
    assert_eq!(after(&frames, 3.6)[1], 0);
    assert_eq!(after(&frames, 2.9)[2], 0);
    assert_eq!(after(&frames, 3.1)[2], 1);
    assert_eq!(after(&frames, 5.1)[2], 2);
}

fn wait(what: &str, condition: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn mistakes_are_reported_where_they_are() {
    for (code, expected) in [
        (
            "sdk.song('assets/song.wav').at(sdk.section('verse'), () => {})",
            "There is no verse in it. It has intro, Hook (chorus), outro",
        ),
        (
            "sdk.song('assets/song.wav').at(sdk.section('Rap'), () => {})",
            "There is no section named 'Rap', and it is not a kind of section",
        ),
        (
            "sdk.song('assets/song.wav').at(sdk.section('chorus', 2), () => {})",
            "There is no section 2 of the kind 'chorus': there are 1",
        ),
        (
            "sdk.at(sdk.section('chorus'), () => {})",
            "section('chorus') is in a song",
        ),
        (
            "sdk.at({ song: 'assets/other.wav', bar: 1 }, () => {})",
            "'assets/other.wav' is not on the timeline",
        ),
        (
            "sdk.song('assets/song.wav').level('vocals')",
            "has no level 'vocals'. It has mix",
        ),
        (
            "sdk.song('assets/song.wav').hits('snare')",
            "has no hits of 'snare'. It has kick",
        ),
        (
            "sdk.song('assets/other.wav').at(sdk.bar(1), () => {})",
            "There is no analysis of 'assets/other.wav' yet. It goes in 'assets/other.analysis.json'",
        ),
    ] {
        let rig = rig(code);
        let _session = rig.open();
        wait("an error", || !rig.errors().is_empty());
        let errors = rig.errors();
        assert!(errors[0].contains(expected), "{errors:?}");
        assert!(errors[0].contains("main.ts:3"), "{errors:?}");
    }
}

#[test]
fn a_wrong_analysis_stops_the_code_where_the_song_is() {
    let rig = rig("sdk.song('assets/song.wav')");
    rig.save_file(
        "assets/song.analysis.json",
        r#"{ "version": 1, "sections": [{ "at": 1 }] }"#,
    );
    let _session = rig.open();
    wait("an error", || !rig.errors().is_empty());
    let errors = rig.errors();
    assert!(
        errors[0].contains("assets/song.analysis.json: sections[0] has neither a kind nor a name"),
        "{errors:?}"
    );
    assert!(errors[0].contains("main.ts:3"), "{errors:?}");
}

#[test]
fn changing_the_analysis_loads_the_code_again() {
    let rig = rig("a.dimmer.set(sdk.song('assets/song.wav').sections.length / 255)");
    let _session = rig.open();
    rig.wait("the sections", |values| values[0] == 3);
    rig.save_file(
        "assets/song.analysis.json",
        r#"{ "version": 1, "sections": [{ "at": 0, "kind": "intro" }] }"#,
    );
    rig.wait("the new sections", |values| values[0] == 1);
    fs::remove_file(rig.path().join("assets/song.analysis.json")).unwrap();
    rig.wait("no sections", |values| values[0] == 0);
    let warnings = rig.messages(LogLevel::Warn);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("There is no analysis of 'assets/song.wav' yet")),
        "{warnings:?}"
    );
}

#[test]
fn a_song_that_changed_since_it_was_analysed_is_warned_of() {
    let rig = rig("sdk.song('assets/song.wav')");
    rig.save_file("assets/song.wav", "the audio as it is now");
    let analysis = r#"{ "version": 1, "audio": { "bytes": 3, "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" } }"#;
    rig.save_file("assets/song.analysis.json", analysis);
    let _session = rig.open();
    wait("a warning", || {
        let warnings = rig.messages(LogLevel::Warn);
        warnings
            .iter()
            .any(|w| w.contains("has changed since it was analysed"))
    });
}
