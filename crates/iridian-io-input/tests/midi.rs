//! MIDI, with ports that only exist inside this computer.
#![cfg(target_os = "macos")]

use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use coremidi::{Client, PacketBuffer, VirtualDestination, VirtualSource};
use iridian_io_input::midi::{Device, Event, Matcher, Midi};
use regex::Regex;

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
    format!("Iridian test {} {name}", std::process::id())
}

fn device(name: &str, matcher: Matcher) -> Device {
    let name = name.into();
    Device { name, matcher }
}

fn start() -> (Midi, Receiver<Event>) {
    let (tx, rx) = mpsc::channel();
    let midi = Midi::start(move |event| drop(tx.send(event))).unwrap();
    (midi, rx)
}

#[track_caller]
fn next(events: &Receiver<Event>) -> Event {
    events.recv_timeout(Duration::from_secs(10)).unwrap()
}

fn source(client: &Client, name: &str, data: &[u8]) -> VirtualSource {
    let source = client.virtual_source(&unique(name)).unwrap();
    let _ = source.received(&PacketBuffer::new(0, data));
    source
}

fn destination(client: &Client, name: &str) -> (VirtualDestination, Receiver<Vec<u8>>) {
    let (tx, rx) = mpsc::channel();
    let destination = client
        .virtual_destination(&unique(name), move |packets| {
            for packet in packets.iter() {
                let _ = tx.send(packet.data().to_vec());
            }
        })
        .unwrap();
    (destination, rx)
}

#[test]
fn devices_can_come_and_go() {
    if no_midi_server() {
        return;
    }
    let (midi, events) = start();
    midi.set_devices(vec![device("pad", Matcher::Name(unique("pad")))]);
    assert!(matches!(next(&events), Event::Missing { device, .. } if device == "pad"));

    let client = Client::new("Iridian test").unwrap();
    let connected = Event::Connected {
        device: "pad".into(),
    };
    for _ in 0..3 {
        let pad = source(&client, "pad", &[]);
        assert_eq!(next(&events), connected);
        pad.received(&PacketBuffer::new(0, &[0x90, 60, 100]))
            .unwrap();
        let expected = Event::Message {
            device: "pad".into(),
            data: vec![0x90, 60, 100],
        };
        assert_eq!(next(&events), expected);
        drop(pad);
        let gone = Event::Disconnected {
            device: "pad".into(),
        };
        assert_eq!(next(&events), gone);
    }
}

#[test]
fn devices_can_be_found_by_a_pattern() {
    if no_midi_server() {
        return;
    }
    let client = Client::new("Iridian test").unwrap();
    let launch = source(&client, "Launchpad X", &[]);
    let other = source(&client, "Other", &[]);
    let (midi, events) = start();
    let pattern = format!("^{}.*X$", unique("Launch"));
    let pattern = Matcher::Pattern(Regex::new(&pattern).unwrap());
    midi.set_devices(vec![device("pads", pattern)]);
    let connected = Event::Connected {
        device: "pads".into(),
    };
    assert_eq!(next(&events), connected);
    other
        .received(&PacketBuffer::new(0, &[0x90, 1, 1]))
        .unwrap();
    launch
        .received(&PacketBuffer::new(0, &[0xB0, 2, 2]))
        .unwrap();
    let expected = Event::Message {
        device: "pads".into(),
        data: vec![0xB0, 2, 2],
    };
    assert_eq!(next(&events), expected);
}

#[test]
fn messages_can_be_sent() {
    if no_midi_server() {
        return;
    }
    let client = Client::new("Iridian test").unwrap();
    let (_lights, sent) = destination(&client, "lights");
    let (midi, events) = start();
    midi.send("lights", vec![0x90, 1, 1]);
    midi.set_devices(vec![device("lights", Matcher::Name(unique("lights")))]);
    let connected = Event::Connected {
        device: "lights".into(),
    };
    assert_eq!(next(&events), connected);
    midi.send("nothing", vec![0x90, 2, 2]);
    midi.send("lights", vec![0x90, 3, 3]);
    let timeout = Duration::from_secs(10);
    assert_eq!(sent.recv_timeout(timeout).unwrap(), [0x90, 3, 3]);
}
