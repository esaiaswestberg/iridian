//! The transport. What is sent goes to loopback.

mod common;

use std::time::{Duration, Instant};

use common::Rig;
use iridian_core::{
    playback::PlaybackCommand,
    transport::{ClockSource, TimeInput},
};
use iridian_show::{ScriptState, Session};

const CODE: &str = "const { transport } = sdk
transport.seek('00:00:10:00')
transport.play()
a.dimmer.set(() => transport.position.value / 255)
b.dimmer.set(() => transport.playing.value ? 1 : 0)
onChange(transport.timecode, (timecode) => console.log(timecode))";

#[track_caller]
fn wait(session: &Session, what: &str, condition: impl Fn(&Session) -> bool) {
    let start = Instant::now();
    while !condition(session) {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn seek(to: &str) -> PlaybackCommand {
    PlaybackCommand::TransportSeek {
        to: TimeInput::Timecode(to.into()),
        initial: false,
    }
}

#[test]
fn it_carries_on_when_the_code_changes() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("to play", |values| values[1] == 255);
    let transport = session.playback().transport.clone();
    assert!((10.0..12.0).contains(&transport.position), "{transport:?}");

    // Saving does not take it back to 10 seconds.
    session.play(seek("00:00:50:00"));
    rig.wait("to seek", |values| values[0] == 50);
    rig.save(&format!("{CODE}\nc.dimmer.set(1)"));
    rig.wait("the new code", |values| {
        assert!(values[0] >= 50, "{values:?}");
        values[2] == 255
    });

    // Not even in Show Lock.
    session.set_locked(true);
    wait(&session, "the lock", |session| session.lock().locked);
    rig.save(&format!("{CODE}\nc.dimmer.set(0.5)"));
    wait(&session, "the change", |session| {
        !session.lock().pending.is_empty()
    });
    let before = session.playback().transport.position;
    let start = Instant::now();
    session.apply_changes();
    rig.wait("the new code", |values| {
        assert!(values[0] >= 50, "{values:?}");
        values[2] == 128
    });
    let moved = session.playback().transport.position - before;
    let passed = start.elapsed().as_secs_f64();
    assert!((moved - passed).abs() < 0.1, "{moved}, {passed}");

    session.play(PlaybackCommand::TransportPause { initial: false });
    rig.wait("to pause", |values| values[1] == 0);
    rig.save(CODE);
    session.set_locked(false);
    rig.wait("the first code again", |values| values[2] == 0);
    assert!(!session.playback().transport.playing);
    assert_eq!(rig.errors(), [""; 0]);
}

#[test]
fn code_controls_it() {
    let rig = Rig::new(
        "const { transport } = sdk
transport.frameRate = '29.97df'
const main = surface('Main')
const press = (name: string, run: () => void, x: number) =>
  main.button(name, { at: [x, 0], mode: 'trigger' }).onPress(run)
press('Play', () => transport.play(), 0)
press('Seek', () => transport.seek('00:01:00;02'), 1)
press('Wrong', () => transport.seek('00:01:00;00'), 2)
press('Follow', () => { transport.source = 'mtc' }, 3)
a.dimmer.set(() => transport.position.value > 60 ? 1 : 0)
b.dimmer.set(() => transport.timecode.value === '00:01:00:02' ? 1 : 0)",
    );
    let session = rig.open();
    wait(&session, "the code", |session| {
        session.script().state == ScriptState::Running
    });
    rig.press(&session, "Seek", true);
    rig.wait("to seek", |values| values == [255, 255, 0]);
    rig.press(&session, "Wrong", true);
    rig.press(&session, "Play", true);
    wait(&session, "to play", |s| s.playback().transport.playing);
    rig.press(&session, "Follow", true);
    wait(&session, "another source", |session| {
        let transport = session.playback().transport.clone();
        transport.source == ClockSource::Mtc && !transport.playing
    });
    // It stays where it was.
    assert!(session.playback().transport.position > 60.0);
    rig.press(&session, "Play", true);
    wait(&session, "a warning", |_| {
        !rig.messages(iridian_script::LogLevel::Warn).is_empty()
    });
    let errors = rig.errors();
    let wrong = "There is no timecode '00:01:00;00' at 29.97df frames per second";
    assert!(errors.len() == 1 && errors[0].contains(wrong), "{errors:?}");
}

#[test]
fn loops_are_only_for_programming() {
    let rig = Rig::new(CODE);
    let session = rig.open();
    rig.wait("to play", |values| values[1] == 255);
    let looped = || PlaybackCommand::TransportLoop {
        from: TimeInput::Seconds(10.0),
        to: TimeInput::Seconds(12.0),
    };
    session.play(looped());
    wait(&session, "the loop", |session| {
        session.playback().transport.looped == Some((10.0, 12.0))
    });

    // Show Lock ends it, and does not let it start again.
    session.set_locked(true);
    wait(&session, "the loop to end", |session| {
        session.lock().locked && session.playback().transport.looped.is_none()
    });
    session.play(looped());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(session.playback().transport.looped, None);
}
