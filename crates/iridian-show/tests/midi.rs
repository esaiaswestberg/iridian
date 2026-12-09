//! MIDI in a running show, with ports that only exist inside this computer.
#![cfg(target_os = "macos")]

mod common;

use std::{
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

use common::{CI_TRIES, Rig, STEPS};
use coremidi::{Client, PacketBuffer, VirtualDestination, VirtualSource};
use iridian_core::control::ControlValue;
use iridian_io_input::midi::Parser;
use iridian_script::LogLevel;
use iridian_show::ScriptState;

/// Our own CI runners are services with nobody logged in, where macOS starts no MIDI server
/// (docs/runners.md). They set `IRIDIAN_NO_MIDI_SERVER`, and these tests are skipped there; CI runs them
/// on GitHub's runners after every push to main. Everywhere else they must pass.
fn no_midi_server() -> bool {
    let skip = std::env::var_os("IRIDIAN_NO_MIDI_SERVER").is_some();
    if skip {
        eprintln!("Skipped: IRIDIAN_NO_MIDI_SERVER is set, so there is no MIDI server here");
    }
    skip
}

/// A name that nothing else has.
fn unique(name: &str) -> String {
    format!("Iridian show test {} {name}", std::process::id())
}

/// On GitHub's runners, the system's MIDI server does not always start at once.
fn client() -> Client {
    for _ in 0..20 {
        if let Ok(client) = Client::new("Iridian test") {
            return client;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    panic!("there is no MIDI");
}

fn aliases(alias: &str) -> String {
    format!(r#", "inputs": {{ "midi": {{ "Pad": {alias} }} }}"#)
}

fn connected(rig: &Rig, times: usize) {
    rig.wait("the device", |_| {
        let messages = rig.messages(LogLevel::Info);
        let connected = messages.iter().filter(|m| m.ends_with("is connected"));
        connected.count() == times
    });
}

fn send(source: &VirtualSource, data: &[u8]) {
    source.received(&PacketBuffer::new(0, data)).unwrap();
}

const CODE: &str = "const pad = sdk.midi('Pad')
a.dimmer.set(pad.cc(1, 48))
b.dimmer.set(pad.note(1, 53))
pad.note(1, 54).onPress(() => c.dimmer.set(1))";

#[test]
fn a_device_drives_fixtures_whenever_it_is_there() {
    if no_midi_server() {
        return;
    }
    let rig = Rig::with_manifest(CODE, &aliases(&format!("{:?}", unique("pad"))));
    let _session = rig.open();
    rig.wait("the warning", |_| {
        let warnings = rig.messages(LogLevel::Warn);
        warnings
            .iter()
            .any(|w| w.starts_with("src/main.ts:3:17: MIDI device 'Pad' is not connected"))
    });
    // The first one in a process is the one that the system tells of changes.
    let client = client();
    for i in 0..2 {
        let pad = client.virtual_source(&unique("pad")).unwrap();
        connected(&rig, i + 1);
        send(&pad, &[0xB0, 48, 127]);
        send(&pad, &[0x90, 53, 127]);
        rig.wait("its values", |values| values == [255, 255, 0]);
        send(&pad, &[0xB0, 48, 0]);
        rig.wait("new values", |values| values == [0, 255, 0]);
        send(&pad, &[0xB0, 48, 127]);
        // What is held is let go of, and everything else stays.
        drop(pad);
        rig.wait("unplugging it", |values| values == [255, 0, 0]);
    }
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn new_code_knows_what_a_device_has_sent() {
    if no_midi_server() {
        return;
    }
    let client = client();
    let pad = client.virtual_source(&unique("pad")).unwrap();
    let rig = Rig::with_manifest(CODE, &aliases(&format!("{:?}", unique("pad"))));
    let session = rig.open();
    connected(&rig, 1);
    send(&pad, &[0xB0, 48, 127]);
    send(&pad, &[0x90, 53, 127]);
    rig.wait("its values", |values| values == [255, 255, 0]);
    rig.save(&format!("{CODE}\nc.dimmer.set(0.2)"));
    // There must be no frame without them.
    rig.wait("the new code", |values| {
        assert_eq!(values[..2], [255, 255]);
        values[2] == 51
    });
    send(&pad, &[0x90, 54, 1]);
    rig.wait("an event", |values| values == [255, 255, 255]);
    assert_eq!(session.script().state, ScriptState::Running);
}

#[test]
fn the_manifest_says_which_device_is_meant() {
    if no_midi_server() {
        return;
    }
    let client = client();
    let first = client.virtual_source(&unique("first")).unwrap();
    let second = client.virtual_source(&unique("second")).unwrap();
    let rig = Rig::with_manifest(CODE, &aliases(&format!("{:?}", unique("first"))));
    let _session = rig.open();
    connected(&rig, 1);
    send(&second, &[0xB0, 48, 0]);
    send(&first, &[0xB0, 48, 127]);
    rig.wait("the first", |values| values[0] == 255);
    let pattern = format!(r#"{{ "match": "test {} sec" }}"#, std::process::id());
    rig.save_manifest(&aliases(&pattern));
    // It takes a moment until it is connected.
    rig.wait("the second", |values| {
        send(&second, &[0xB0, 48, 0]);
        values[0] == 0
    });
}

/// A device that can be told things.
fn receiver(client: &Client, name: &str) -> (VirtualDestination, Receiver<Vec<u8>>) {
    let (tx, rx) = mpsc::channel();
    let mut parser = Parser::default();
    let destination = client.virtual_destination(&unique(name), move |packets| {
        for packet in packets.iter() {
            parser.parse(packet.data(), |message| drop(tx.send(message.to_vec())));
        }
    });
    (destination.unwrap(), rx)
}

#[track_caller]
fn expect(sent: &Receiver<Vec<u8>>, expected: &[u8]) {
    let start = Instant::now();
    let mut others = Vec::new();
    while start.elapsed() < Duration::from_secs(10) {
        match sent.recv_timeout(Duration::from_millis(100)) {
            Ok(message) if message == expected => return,
            Ok(message) => others.push(message),
            Err(_) => {}
        }
    }
    panic!("{expected:?} was not sent, but {others:?}");
}

fn nothing(sent: &Receiver<Vec<u8>>) {
    let message = sent.recv_timeout(Duration::from_millis(500));
    assert!(message.is_err(), "{message:?}");
}

const BOUND: &str = "const pad = sdk.midi('Pad')
const main = surface('Main')
const speed = main.fader('Speed', { at: [0, 0], range: [60, 180], step: 1 })
const flash = main.button('Flash', { at: [1, 0] })
pad.cc(1, 48).bind(speed, { feedback: true })
pad.note(1, 53).bind(flash, { feedback: { on: 5, off: 1 } })
a.dimmer.set(() => (speed.value - 60) / 120)
b.dimmer.set(() => flash.value ? 1 : 0)";

#[test]
fn a_device_operates_controls_and_shows_where_they_are() {
    if no_midi_server() {
        return;
    }
    let rig = Rig::with_manifest(BOUND, &aliases(&format!("{:?}", unique("pad"))));
    let session = rig.open();
    rig.wait("the warning", |_| !rig.messages(LogLevel::Warn).is_empty());
    let client = client();
    let (_lights, sent) = receiver(&client, "pad");
    // It is told everything when it comes.
    expect(&sent, &[0xB0, 48, 0]);
    expect(&sent, &[0x90, 53, 1]);
    let pad = client.virtual_source(&unique("pad")).unwrap();
    // That takes a moment.
    rig.wait("the device", |values| {
        send(&pad, &[0xB0, 48, 127]);
        values[0] == 255
    });
    rig.wait_for(&session, "Speed", ControlValue::Number(180.0));
    std::thread::sleep(Duration::from_millis(500));
    while sent.try_recv().is_ok() {}

    // It is not told what it has said itself.
    send(&pad, &[0xB0, 48, 64]);
    rig.wait_for(&session, "Speed", ControlValue::Number(120.0));
    nothing(&sent);
    rig.set(&session, "Speed", ControlValue::Number(90.0));
    expect(&sent, &[0xB0, 48, 32]);

    send(&pad, &[0x90, 53, 100]);
    expect(&sent, &[0x90, 53, 5]);
    rig.wait("the flash", |values| values[1] == 255);
    // Even if the code changes while it is held.
    rig.save(&format!("{BOUND}\nc.dimmer.set(1)"));
    rig.wait("the new code", |values| {
        assert_eq!(values[1], 255);
        values[2] == 255
    });
    send(&pad, &[0x80, 53, 0]);
    rig.wait("the release", |values| values[1] == 0);
    expect(&sent, &[0x90, 53, 1]);
    rig.press(&session, "Flash", true);
    expect(&sent, &[0x90, 53, 5]);
    rig.press(&session, "Flash", false);
    expect(&sent, &[0x90, 53, 1]);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn knobs_can_send_how_far_they_are_turned() {
    if no_midi_server() {
        return;
    }
    let code = "const pad = sdk.midi('Pad')
const main = surface('Main')
const endless = main.encoder('Endless', { at: [0, 0], range: null, step: 0.5 })
const speed = main.encoder('Speed', { at: [1, 0], range: [60, 180], default: 100, step: 1 })
const level = main.encoder('Level', { at: [2, 0], range: [0, 1], step: 0.1 })
pad.cc(1, 16).bind(endless, { relative: 'twos-complement' })
pad.cc(1, 17).bind(speed, { relative: 'sign-bit' })
pad.cc(1, 18).bind(level, { relative: 'offset-64' })";
    let client = client();
    let pad = client.virtual_source(&unique("pad")).unwrap();
    let rig = Rig::with_manifest(code, &aliases(&format!("{:?}", unique("pad"))));
    let session = rig.open();
    connected(&rig, 1);
    let expect = |data: &[&[u8]], id, value| {
        for data in data {
            send(&pad, data);
        }
        rig.wait_for(&session, id, ControlValue::Number(value));
    };
    // All that arrive at once count.
    expect(
        &[&[0xB0, 16, 1], &[0xB0, 16, 1], &[0xB0, 16, 3]],
        "Endless",
        2.5,
    );
    expect(&[&[0xB0, 16, 127], &[0xB0, 16, 120]], "Endless", -2.0);
    expect(&[&[0xB0, 17, 2], &[0xB0, 17, 65]], "Speed", 101.0);
    expect(&[&[0xB0, 17, 127]], "Speed", 60.0);
    expect(&[&[0xB0, 18, 67]], "Level", 0.3);
    expect(&[&[0xB0, 18, 63]], "Level", 0.2);
    // New code does not turn it again.
    rig.save(&format!("{code}\na.dimmer.set(1)"));
    rig.wait("the new code", |values| values[0] == 255);
    rig.wait_for(&session, "Level", ControlValue::Number(0.2));
    rig.wait_for(&session, "Endless", ControlValue::Number(-2.0));
    expect(&[&[0xB0, 18, 65]], "Level", 0.3);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn messages_can_be_sent() {
    if no_midi_server() {
        return;
    }
    let client = client();
    let (_lights, sent) = receiver(&client, "pad");
    let code = "const { send } = sdk.midi('Pad')
const go = surface('Main').button('Go', { at: [0, 0], mode: 'trigger' })
send.note(1, 53, 127)
go.onPress(() => {
  send.cc(16, 1, 2); send.pitchBend(2, 8192); send.programChange(3, 4); send.message([0xf0, 1, 2, 0xf7])
  send.cc(1, 1, 128)
})";
    let rig = Rig::with_manifest(code, &aliases(&format!("{:?}", unique("pad"))));
    let session = rig.open();
    expect(&sent, &[0x90, 53, 127]);
    rig.wait("the code", |_| {
        session.script().state == ScriptState::Running
    });
    rig.press(&session, "Go", true);
    expect(&sent, &[0xBF, 1, 2]);
    expect(&sent, &[0xE1, 0, 64]);
    expect(&sent, &[0xC2, 4]);
    expect(&sent, &[0xF0, 1, 2, 0xF7]);
    rig.wait("the error", |_| !rig.errors().is_empty());
    let errors = rig.errors();
    assert!(
        errors[0].contains("A value must be a whole number from 0 to 127, not 128"),
        "{errors:?}"
    );
}

/// Sends a message that says when it was sent, as tests do not always get to run on time.
fn send_at(source: &VirtualSource, at: Instant, data: &[u8]) {
    #[repr(C)]
    struct Timebase(u32, u32);
    unsafe extern "C" {
        fn mach_absolute_time() -> u64;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
    }
    let mut base = Timebase(1, 1);
    unsafe { mach_timebase_info(&mut base) };
    let late = at.elapsed().as_nanos() as u64 * u64::from(base.1) / u64::from(base.0);
    let time = unsafe { mach_absolute_time() } - late;
    source.received(&PacketBuffer::new(time, data)).unwrap();
}

#[test]
fn the_tempo_follows_a_clock() {
    if no_midi_server() {
        return;
    }
    let code = "sdk.tempo.source = 'midi-clock'
sdk.tempo.midiClockDevice = 'Pad'
a.dimmer.set(() => sdk.tempo.bpm / 255)";
    let client = client();
    let pad = client.virtual_source(&unique("pad")).unwrap();
    let other = client.virtual_source(&unique("other")).unwrap();
    let rig = Rig::with_manifest(code, &aliases(&format!("{:?}", unique("pad"))));
    let session = rig.open();
    rig.wait("the code", |values| values[0] == 120);
    std::thread::sleep(Duration::from_millis(500));

    // Sends as many ticks as asked, and returns how far off the beat usually is.
    let beat = 60.0 / 150.0;
    let play = |count: u32| {
        let start = Instant::now();
        let mut off = Vec::new();
        for i in 0..count {
            let at = start + Duration::from_secs_f64(beat / 24.0) * i;
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            send_at(&pad, at, &[0xF8]);
            // Nobody listens to that.
            send(&other, &[0xF8]);
            let moment = session.playback();
            off.push((moment.beat - start.elapsed().as_secs_f64() / beat).abs());
        }
        off.drain(..off.len() / 2);
        off.sort_by(f64::total_cmp);
        off[off.len() / 2]
    };
    play(48);
    rig.wait("the tempo", |values| values[0].abs_diff(150) <= 1);
    send(&pad, &[0xFA]);
    // Within 40 ms, which includes that the moment is that of the next frame.
    let off = play(120);
    assert!(off < 0.1, "{off}");
    send(&pad, &[0xFC]);
    let before = session.playback();
    // It goes on by itself when there is nothing any more.
    std::thread::sleep(Duration::from_secs(2));
    let moment = session.playback();
    assert!((moment.bpm - 150.0).abs() < 1.0, "{}", moment.bpm);
    let passed = moment.beat - before.beat;
    let expected = (moment.time - before.time).as_secs_f64() / beat;
    assert!((passed - expected).abs() < 0.3, "{passed} {expected}");
    session.play(iridian_core::playback::PlaybackCommand::Bpm { bpm: 90.0 });
    rig.wait("another tempo", |values| values[0] == 90);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

/// Sends MTC at 25 frames per second, as if it had been 0 at `origin`, until some time.
fn send_mtc(source: &VirtualSource, origin: Instant, until: Instant, stop: &AtomicBool) {
    let mut quarter = (origin.elapsed().as_millis() / 10).next_multiple_of(8) as u64;
    loop {
        let at = origin + Duration::from_millis(quarter * 10);
        if at > until || stop.load(SeqCst) {
            return;
        }
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        // Each time is sent in eight parts, which takes two frames.
        let frame = quarter / 8 * 2;
        let seconds = frame / 25;
        let parts = [
            frame % 25,
            seconds % 60,
            seconds / 60 % 60,
            (seconds / 3600) | (1 << 5),
        ];
        let i = quarter % 8;
        let part = parts[i as usize / 2] >> (4 * (i % 2)) & 0xF;
        send_at(source, at, &[0xF1, (i << 4 | part) as u8]);
        quarter += 1;
    }
}

#[test]
fn the_transport_follows_timecode_from_a_device() {
    if no_midi_server() {
        return;
    }
    let code = format!(
        "{STEPS}
sdk.transport.source = 'mtc'
b.dimmer.set(() => sdk.transport.playing.value ? 1 : 0)"
    );
    let client = client();
    let pad = client.virtual_source(&unique("pad")).unwrap();
    let pad_name = unique("pad");
    let more = format!(r#", "inputs": {{ "timecode": {{ "mtc": {pad_name:?} }} }}"#);
    let rig = Rig::with_manifest(&code, &more);
    let session = rig.open();
    rig.wait("the code", |_| {
        !session.playback().playback.effects.is_empty()
    });
    std::thread::sleep(Duration::from_millis(500));

    // After five minutes.
    let origin = Instant::now() - Duration::from_secs(300);
    let position = |at: Instant| at.duration_since(origin).as_secs_f64();
    let until = Instant::now() + Duration::from_secs(6) * CI_TRIES;
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| send_mtc(&pad, origin, until, &stop));
        rig.wait("to play", |values| values[1] == 255);
        rig.check_steps(Duration::from_secs(5), 0.04, position);
        stop.store(true, SeqCst);
    });
    // It freewheels for a second, and then holds.
    let stopped = Instant::now();
    rig.wait("to hold", |values| values[1] == 0);
    let took = stopped.elapsed().as_secs_f64();
    assert!((0.7..1.5).contains(&took), "{took}");
    let held = session.playback().transport.position;
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(session.playback().transport.position, held);

    // A full frame only goes somewhere.
    send(&pad, &[0xF0, 0x7F, 0x7F, 1, 1, 1 << 5, 2, 3, 5, 0xF7]);
    let start = Instant::now();
    while session.playback().transport.position != 123.2 {
        let transport = &session.playback().transport;
        assert!(start.elapsed() < Duration::from_secs(5), "{transport:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!session.playback().transport.playing);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}
