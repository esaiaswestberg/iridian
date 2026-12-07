//! OSC in a running show. Everything goes to loopback.

mod common;

use std::{
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

use common::Rig;
use iridian_core::control::ControlValue;
use iridian_script::LogLevel;
use iridian_show::ScriptState;
use rosc::{OscMessage, OscPacket, OscType};

/// Another app.
struct Peer {
    socket: UdpSocket,
    /// Where Iridian listens.
    iridian: SocketAddr,
}

impl Peer {
    fn new(port: u16) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let timeout = Duration::from_millis(100);
        socket.set_read_timeout(Some(timeout)).unwrap();
        let iridian = SocketAddr::from(([127, 0, 0, 1], port));
        Self { socket, iridian }
    }

    fn port(&self) -> u16 {
        self.socket.local_addr().unwrap().port()
    }

    fn send(&self, address: &str, args: Vec<OscType>) {
        let addr = address.into();
        let packet = OscPacket::Message(OscMessage { addr, args });
        let packet = rosc::encoder::encode(&packet).unwrap();
        self.socket.send_to(&packet, self.iridian).unwrap();
    }

    fn receive(&self) -> Option<(String, Vec<OscType>)> {
        let mut buffer = [0; 1500];
        let length = self.socket.recv(&mut buffer).ok()?;
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("{packet:?}");
        };
        Some((message.addr, message.args))
    }

    #[track_caller]
    fn expect(&self, address: &str, args: &[OscType]) {
        let start = Instant::now();
        let mut others = Vec::new();
        while start.elapsed() < Duration::from_secs(10) {
            match self.receive() {
                Some((a, b)) if a == address && b == args => return,
                other => others.extend(other),
            }
        }
        panic!("{address} {args:?} was not sent, but {others:?}");
    }

    #[track_caller]
    fn nothing(&self) {
        for _ in 0..5 {
            assert_eq!(self.receive(), None);
        }
    }
}

fn free_port() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

fn osc(port: u16, more: &str) -> String {
    format!(r#", "inputs": {{ "osc": {{ "host": "127.0.0.1", "port": {port}{more} }} }}"#)
}

#[track_caller]
fn listening(rig: &Rig, port: u16) {
    rig.wait("listening", |_| {
        let messages = rig.messages(LogLevel::Info);
        messages.contains(&format!("Listening for OSC on 127.0.0.1:{port}"))
    });
}

const CODE: &str = "const { osc } = sdk
const main = surface('Main')
const master = main.fader('Master', { at: [0, 0] })
const speed = main.fader('Speed', { at: [1, 0], range: [60, 180] })
const flash = main.button('Flash', { at: [2, 0] })
const go = main.button('Go', { at: [3, 0], mode: 'trigger' })
osc('/master').bind(master)
osc('/speed').bind(speed, { range: [0, 100] })
osc('/flash').bind(flash)
osc('/go').bind(go)
go.onPress(() => c.dimmer.set(1))
osc.on('/cue/*/go', ({ address }) => console.log('go', address))
a.dimmer.set(master)
b.dimmer.set(() => flash.value ? 1 : 0)";

#[test]
fn controls_and_other_apps_stay_in_sync() {
    let port = free_port();
    let rig = Rig::with_manifest(CODE, &osc(port, ""));
    let session = rig.open();
    let peer = Peer::new(port);
    listening(&rig, port);
    let float = |value: f32| [OscType::Float(value)];
    peer.send("/master", float(0.8).into());
    rig.wait("the fader", |values| values[0] == 204);
    // It is not told what it has said itself, or about anything that it does not use.
    peer.nothing();
    rig.set(&session, "Master", ControlValue::Number(0.2));
    peer.expect("/master", &float(0.2));
    rig.set(&session, "Speed", ControlValue::Number(90.0));
    peer.nothing();

    peer.send("/speed", vec![OscType::Int(50)]);
    rig.wait_for(&session, "Speed", ControlValue::Number(120.0));
    rig.set(&session, "Speed", ControlValue::Number(180.0));
    peer.expect("/speed", &float(100.0));

    peer.send("/flash", float(1.0).into());
    rig.wait("the flash", |values| values[1] == 255);
    peer.send("/flash", vec![OscType::Bool(false)]);
    rig.wait("the release", |values| values[1] == 0);
    rig.press(&session, "Flash", true);
    peer.expect("/flash", &float(1.0));
    peer.send("/go", vec![]);
    rig.wait("the trigger", |values| values[2] == 255);

    // The last one to send is the one that is told.
    let other = Peer::new(port);
    other.send("/master", float(1.0).into());
    rig.wait("the other app", |values| values[0] == 255);
    rig.set(&session, "Master", ControlValue::Number(0.4));
    other.expect("/master", &float(0.4));

    // Code that has just been loaded knows all that.
    while peer.receive().is_some() {}
    rig.save(&format!("{CODE}\nc.dimmer.set(0.2)"));
    rig.wait("the new code", |values| values[2] == 51);
    rig.set(&session, "Master", ControlValue::Number(0.6));
    other.expect("/master", &float(0.6));
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn messages_can_be_sent() {
    let peer = Peer::new(1);
    let to = format!("127.0.0.1:{}", peer.port());
    let rig = Rig::new(&format!(
        "sdk.osc.send('{to}', '/a', [1, 0.5, sdk.osc.float(2), 'x', true, 2 ** 40])
sdk.osc.send('localhost:{}', '/b')",
        peer.port()
    ));
    let session = rig.open();
    let expected = [
        OscType::Int(1),
        OscType::Float(0.5),
        OscType::Float(2.0),
        OscType::String("x".into()),
        OscType::Bool(true),
        OscType::Float(2f32.powi(40)),
    ];
    peer.expect("/a", &expected);
    peer.expect("/b", &[]);

    // Not by code that does not work.
    while peer.receive().is_some() {}
    rig.save(&format!("sdk.osc.send('{to}', '/c'); throw new Error('x')"));
    rig.wait("the error", |_| {
        session.script().state == ScriptState::Failed
    });
    peer.nothing();
}

#[test]
fn the_manifest_says_where_to_listen() {
    let port = free_port();
    let answers = Peer::new(1);
    let more = format!(r#", "feedbackPort": {}"#, answers.port());
    let rig = Rig::with_manifest(CODE, &osc(port, &more));
    let session = rig.open();
    let peer = Peer::new(port);
    listening(&rig, port);
    peer.send("/master", vec![OscType::Float(1.0)]);
    rig.wait("the first port", |values| values[0] == 255);
    rig.set(&session, "Master", ControlValue::Number(0.2));
    answers.expect("/master", &[OscType::Float(0.2)]);
    assert_eq!(peer.receive(), None);

    let port = free_port();
    rig.save_manifest(&osc(port, ""));
    let peer = Peer::new(port);
    listening(&rig, port);
    peer.send("/master", vec![OscType::Float(0.0)]);
    rig.wait("the second port", |values| values[0] == 0);

    // Something else uses this one.
    let used = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = used.local_addr().unwrap().port();
    rig.save_manifest(&osc(port, ""));
    rig.wait("the error", |_| {
        let errors = rig.errors();
        errors
            .iter()
            .any(|e| e.starts_with(&format!("OSC cannot be received on 127.0.0.1:{port}: ")))
    });
}

#[test]
fn nothing_is_lost_while_code_is_replaced() {
    let port = free_port();
    let code = "const go = surface('Main').fader('Count', { at: [0, 0], range: [0, 1000] })
sdk.osc.on('/go', () => { go.value += 1 })";
    let rig = Rig::with_manifest(code, &osc(port, ""));
    let session = rig.open();
    listening(&rig, port);
    let peer = Peer::new(port);
    for i in 0..100 {
        if i % 20 == 10 {
            rig.save(&format!("{code}\nc.dimmer.set(0.{i})"));
        }
        peer.send("/go", vec![OscType::Int(i)]);
        std::thread::sleep(Duration::from_millis(20));
    }
    rig.wait("the last code", |values| values[2] == 229);
    std::thread::sleep(Duration::from_millis(500));
    let Some(ControlValue::Number(count)) = rig.value(&session, "Count") else {
        panic!();
    };
    // One that is seen just as the code is replaced may count twice.
    assert!((100.0..=105.0).contains(&count), "{count}");
}
