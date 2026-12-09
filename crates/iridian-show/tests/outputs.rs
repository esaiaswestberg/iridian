//! From TypeScript to packets on the network, all on loopback.

use std::{
    fs,
    net::UdpSocket,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_show::{Log, Session, SessionOptions};

/// Receives what one output sends.
struct Receiver(UdpSocket);

impl Receiver {
    fn new() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        Self(socket)
    }

    fn port(&self) -> u16 {
        self.0.local_addr().unwrap().port()
    }

    fn packet(&self) -> Option<Vec<u8>> {
        let mut buffer = [0; 1500];
        let length = self.0.recv(&mut buffer).ok()?;
        Some(buffer[..length].to_vec())
    }

    /// Waits for a packet that meets a condition.
    #[track_caller]
    fn expect(&self, condition: impl Fn(&[u8]) -> bool) -> Vec<u8> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Some(packet) = self.packet()
                && condition(&packet)
            {
                return packet;
            }
        }
        panic!("no such packet")
    }

    /// Waits until no more packets arrive that meet a condition.
    #[track_caller]
    fn expect_silence(&self, condition: impl Fn(&[u8]) -> bool) {
        let start = Instant::now();
        while self.count(&condition) > 0 {
            assert!(start.elapsed() < Duration::from_secs(10), "still sending");
        }
    }

    /// How many packets arrive, and that meet a condition, in a second.
    fn count(&self, condition: impl Fn(&[u8]) -> bool) -> usize {
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed() < Duration::from_secs(1) {
            count += usize::from(self.packet().is_some_and(|p| condition(&p)));
        }
        count
    }
}

/// The values in an ArtDmx packet for Art-Net universe 0.
fn artnet(packet: &[u8]) -> Option<&[u8]> {
    (packet.starts_with(b"Art-Net\0\x00\x50") && packet[14..16] == [0, 0]).then(|| &packet[18..])
}

/// The values in an sACN packet for universe 1.
fn sacn(packet: &[u8]) -> Option<&[u8]> {
    (packet.len() == 638 && packet[113..115] == [0, 1]).then(|| &packet[126..])
}

fn save(project: &Path, code: &str) {
    let imports = "import { fixture } from '@iridian-dmx/sdk'
import { Dimmer } from '@iridian-dmx/fixtures-generic'
const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })";
    let code = format!("{imports}\n{code}");
    fs::write(project.join("src/main.ts"), code).unwrap();
}

/// Waits for the system to report what has been written. Otherwise, it does so once the project is
/// open, which is then loaded again in the middle of a test.
fn settle() {
    std::thread::sleep(Duration::from_millis(500));
}

fn manifest(project: &Path, outputs: &[String]) {
    let outputs = outputs.join(",");
    let manifest = format!(r#"{{ "name": "Test", "outputs": [{outputs}] }}"#);
    fs::write(project.join("iridian.json"), manifest).unwrap();
}

fn output(kind: &str, port: u16, extra: &str) -> String {
    format!(r#"{{ "type": "{kind}", "universe": 1, "host": "127.0.0.1", "port": {port}{extra} }}"#)
}

#[test]
fn a_dimmer_goes_out_over_art_net_and_sacn_and_errors_do_not_stop_it() {
    let (a, s) = (Receiver::new(), Receiver::new());
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    fs::create_dir(project.join("src")).unwrap();
    manifest(
        project,
        &[output("artnet", a.port(), ""), output("sacn", s.port(), "")],
    );
    save(project, "front.dimmer.set(0.5)");
    settle();
    let session = Session::open(project, Arc::new(Log::new())).unwrap();

    let packet = a.expect(|p| artnet(p).is_some());
    assert_eq!(artnet(&packet).unwrap()[..3], [128, 0, 0]);
    let packet = s.expect(|p| sacn(p).is_some());
    assert_eq!(sacn(&packet).unwrap()[..3], [128, 0, 0]);
    assert_eq!(&packet[44..49], b"Test\0");

    // Broken code, in several ways.
    for code in ["throw new Error('oops')", "const = 1", "for (;;) {}"] {
        save(project, &format!("front.dimmer.set(0)\n{code}"));
        let lit = |values: Option<&[u8]>| values.is_some_and(|v| v[0] == 128);
        let mut frames = a.count(|p| lit(artnet(p)));
        assert!(frames >= 30, "{code}: {frames} Art-Net frames in a second");
        // This socket was not read meanwhile, so some may be old.
        frames = s.count(|p| lit(sacn(p)));
        assert!(frames >= 30, "{code}: {frames} sACN frames in a second");
    }

    save(project, "front.dimmer.set(1)");
    a.expect(|p| artnet(p).is_some_and(|v| v[0] == 255));
    s.expect(|p| sacn(p).is_some_and(|v| v[0] == 255));

    let outputs = session.outputs();
    let names: Vec<_> = outputs.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Art-Net", "sACN"]);
    drop(session);
    s.expect(|p| p.len() == 638 && p[112] & 0x40 != 0);
}

#[test]
fn blackout_sends_zeros_and_disabled_outputs_send_nothing() {
    let a = Receiver::new();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    fs::create_dir(project.join("src")).unwrap();
    manifest(project, &[output("artnet", a.port(), "")]);
    save(project, "front.dimmer.set(0.5)");
    settle();
    let session = Session::open_with(
        project,
        Arc::new(Log::new()),
        SessionOptions {
            outputs_enabled: false,
            ..Default::default()
        },
    )
    .unwrap();
    let level = |value| move |p: &[u8]| artnet(p).is_some_and(|v| v[0] == value);
    assert_eq!(a.count(|p| artnet(p).is_some()), 0);
    session.set_outputs_enabled(true);
    a.expect(level(128));

    session.set_blackout(true);
    a.expect(level(0));
    session.set_blackout(false);
    a.expect(level(128));

    let json = session.outputs()[0].json.clone();
    session.set_output_enabled(0, &json, false);
    a.expect_silence(|p| artnet(p).is_some());
    session.set_output_enabled(0, &json, true);
    a.expect(level(128));

    // From code, only once it has loaded.
    let code = "import { output } from '@iridian-dmx/sdk'\noutput.blackout()";
    save(project, &format!("{code}\nthrow 1"));
    assert!(a.count(level(128)) >= 30);
    assert!(!session.blackout());
    save(project, code);
    a.expect(level(0));
    save(
        project,
        "import { output } from '@iridian-dmx/sdk'\noutput.blackout(false)\nfront.dimmer.set(1)",
    );
    a.expect(level(255));
}

#[test]
fn changing_the_manifest_changes_only_the_outputs_it_is_about() {
    let (a, s) = (Receiver::new(), Receiver::new());
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    fs::create_dir(project.join("src")).unwrap();
    let (artnet_on, sacn_on) = (output("artnet", a.port(), ""), output("sacn", s.port(), ""));
    manifest(project, &[artnet_on.clone(), sacn_on]);
    save(project, "front.dimmer.set(0.5)");
    settle();
    let session = Session::open(project, Arc::new(Log::new())).unwrap();
    s.expect(|p| sacn(p).is_some());

    // Off: ends with a terminated stream, and then silence.
    manifest(
        project,
        &[
            artnet_on.clone(),
            output("sacn", s.port(), r#", "enabled": false"#),
        ],
    );
    s.expect(|p| p.len() == 638 && p[112] & 0x40 != 0);
    s.expect_silence(|p| sacn(p).is_some());
    assert!(a.count(|p| artnet(p).is_some()) >= 30);

    // Back on: the same output as before, so the sequence numbers carry on.
    manifest(project, &[artnet_on, output("sacn", s.port(), "")]);
    let packet = s.expect(|p| sacn(p).is_some());
    assert!(packet[111] > 0);

    manifest(
        project,
        &[
            r#"{ "type": "enttec-pro", "universes": [1, 2, 3] }"#.into(),
            r#"{ "type": "sacn", "universe": 1, "interface": "nope0" }"#.into(),
        ],
    );
    a.expect_silence(|p| artnet(p).is_some());
    let outputs = session.outputs();
    let errors: Vec<_> = outputs
        .iter()
        .map(|o| o.status.clone().unwrap_err())
        .collect();
    assert!(errors[0].contains("1 universe at most"), "{errors:?}");
    assert!(errors[1].contains("nope0"), "{errors:?}");
}

#[test]
fn outputs_disabled_by_hand_stay_so_until_the_manifest_says_otherwise() {
    let (a, s, b) = (Receiver::new(), Receiver::new(), Receiver::new());
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    fs::create_dir(project.join("src")).unwrap();
    let write = |name: &str, outputs: &[String]| {
        let outputs = outputs.join(",");
        let manifest = format!(r#"{{ "name": "{name}", "outputs": [{outputs}] }}"#);
        fs::write(project.join("iridian.json"), manifest).unwrap();
    };
    let (first, second) = (output("artnet", a.port(), ""), output("sacn", s.port(), ""));
    let other = output("artnet", b.port(), "");
    write("Test", &[first.clone(), second.clone()]);
    save(project, "front.dimmer.set(0.5)");
    settle();
    let session = Session::open(project, Arc::new(Log::new())).unwrap();
    a.expect(|p| artnet(p).is_some());
    s.expect(|p| sacn(p).is_some());
    for (i, output) in session.outputs().iter().enumerate() {
        session.set_output_enabled(i, &output.json, false);
    }
    let silent = || {
        a.expect_silence(|p| artnet(p).is_some());
        s.expect_silence(|p| sacn(p).is_some());
        let outputs = session.outputs();
        let enabled: Vec<_> = outputs.iter().map(|o| o.enabled).collect();
        assert!(!enabled[0] && !enabled[1], "{enabled:?}");
    };
    silent();

    // Something else changes. sACN starts again, as it sends the name of the show.
    write("Renamed", &[first.clone(), second.clone(), other.clone()]);
    b.expect(|p| artnet(p).is_some());
    silent();

    // They change, but not in that.
    let port = b.port();
    let changed = [
        output("artnet", a.port(), r#", "name": "Front""#),
        output("sacn", s.port(), r#", "priority": 50"#),
        output("artnet", port, r#", "enabled": false"#),
    ];
    write("Renamed", &changed);
    b.expect_silence(|p| artnet(p).is_some());
    silent();

    // The manifest says so.
    let off = [
        output("artnet", a.port(), r#", "enabled": false"#),
        output("sacn", s.port(), r#", "enabled": false"#),
        other.clone(),
    ];
    write("Renamed", &off);
    b.expect(|p| artnet(p).is_some());
    silent();
    write("Renamed", &[first, second, other]);
    a.expect(|p| artnet(p).is_some());
    s.expect(|p| sacn(p).is_some());
}

/// The page, the last page and the universes of an sACN universe discovery packet.
fn discovery(packet: &[u8]) -> Option<(u8, u8, Vec<u16>)> {
    let vectors = packet.len() >= 120 && packet[18..22] == [0, 0, 0, 8];
    (vectors && packet[40..44] == [0, 0, 0, 2]).then(|| {
        let (universes, _) = packet[120..].as_chunks();
        let universes = universes.iter().copied().map(u16::from_be_bytes);
        (packet[118], packet[119], universes.collect())
    })
}

#[test]
fn many_sacn_universes_are_announced() {
    let s = Receiver::new();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    fs::create_dir(project.join("src")).unwrap();
    let port = s.port();
    // Slow enough for the receiver to keep up. Half of the universes are not used.
    let manifest = format!(
        r#"{{ "name": "Test", "frameRate": 2, "outputs": [
            {{ "type": "sacn", "universes": "1-2000", "host": "127.0.0.1", "port": {port} }} ] }}"#
    );
    fs::write(project.join("iridian.json"), manifest).unwrap();
    let code = "import { universe } from '@iridian-dmx/sdk'
for (let i = 1; i <= 1000; i++) universe(i).channel(1).set(1)";
    fs::write(project.join("src/main.ts"), code).unwrap();
    settle();
    let session = Session::open(project, Arc::new(Log::new())).unwrap();

    let expect = |page| {
        let packet = s.expect(|p| discovery(p).is_some_and(|(p, _, _)| p == page));
        discovery(&packet).unwrap()
    };
    assert_eq!(expect(0), (0, 1, (1..=512).collect()));
    assert_eq!(expect(1), (1, 1, (513..=1000).collect()));

    // Off, so there is nothing to announce, also when it would be time to.
    session.set_outputs_enabled(false);
    s.expect_silence(|_| true);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(11) {
        assert_eq!(s.packet(), None);
    }
    session.set_outputs_enabled(true);
    assert_eq!(expect(0), (0, 1, (1..=512).collect()));
}
