//! MIDI in a running show, with ports that only exist inside this computer.
#![cfg(target_os = "macos")]

mod common;

use common::Rig;
use coremidi::{Client, PacketBuffer, VirtualSource};
use iridian_script::LogLevel;
use iridian_show::ScriptState;

/// A name that nothing else has.
fn unique(name: &str) -> String {
    format!("Iridian show test {} {name}", std::process::id())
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
    let rig = Rig::with_manifest(CODE, &aliases(&format!("{:?}", unique("pad"))));
    let _session = rig.open();
    rig.wait("the warning", |_| {
        let warnings = rig.messages(LogLevel::Warn);
        warnings
            .iter()
            .any(|w| w.starts_with("src/main.ts:3:17: MIDI device 'Pad' is not connected"))
    });
    // The first one in a process is the one that the system tells of changes.
    let client = Client::new("Iridian test").unwrap();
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
    let client = Client::new("Iridian test").unwrap();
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
    let client = Client::new("Iridian test").unwrap();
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
