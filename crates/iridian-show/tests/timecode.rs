//! Art-Net timecode, on loopback.

mod common;

use std::{
    net::{SocketAddr, UdpSocket},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant},
};

use common::{CI_TRIES, Rig, STEPS};
use iridian_engine::make_current_thread_realtime;
use iridian_show::Session;

/// A sender on its own address. All addresses that start with 127 are this computer, but only the first
/// is always there, so streams tell them apart.
struct Sender {
    socket: UdpSocket,
    to: SocketAddr,
    stream: u8,
    /// Its number and how many frames per second it has.
    rate: (u8, u64),
}

impl Sender {
    fn new(port: u16, stream: u8, rate: (u8, u64)) -> Self {
        Self {
            socket: UdpSocket::bind("127.0.0.1:0").unwrap(),
            to: SocketAddr::from(([127, 0, 0, 1], port)),
            stream,
            rate,
        }
    }

    /// The number of a frame. If it is drop-frame, there must be none to drop before it.
    fn send(&self, frame: u64) {
        let (kind, fps) = self.rate;
        let seconds = frame / fps;
        let mut packet = *b"Art-Net\0\x00\x97\x00\x0e\0\0\0\0\0\0\0";
        packet[13] = self.stream;
        packet[14] = (frame % fps) as u8;
        packet[15] = (seconds % 60) as u8;
        packet[16] = (seconds / 60) as u8;
        packet[18] = kind;
        self.socket.send_to(&packet, self.to).unwrap();
    }

    /// Sends what there is at a time, if it was 0 at `origin`, until some time.
    fn run(&self, origin: Instant, until: Instant, stop: &AtomicBool) {
        let fps = match self.rate {
            (2, _) => 30.0 / 1.001,
            (_, fps) => fps as f64,
        };
        // As this tests what is received, not how well this can send.
        make_current_thread_realtime(Duration::from_secs_f64(1.0 / fps)).unwrap();
        let mut frame = (origin.elapsed().as_secs_f64() * fps).ceil();
        let mut late = Vec::new();
        loop {
            let at = origin + Duration::from_secs_f64(frame / fps);
            if at > until || stop.load(SeqCst) {
                break;
            }
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            self.send(frame as u64);
            late.push(at.elapsed().as_secs_f64() * 1000.0);
            frame += 1.0;
        }
        late.sort_by(f64::total_cmp);
        if let Some(most) = late.last() {
            let usually = late[late.len() / 2];
            eprintln!("sent {usually:.1} ms late usually, {most:.1} ms at most");
        }
    }
}

static NEVER: AtomicBool = AtomicBool::new(false);

/// A port that nothing else uses.
fn port() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

fn rig(port: u16) -> Rig {
    let code = format!(
        "{STEPS}
sdk.transport.source = 'artnet-tc'
b.dimmer.set(() => sdk.transport.playing.value ? 1 : 0)"
    );
    let timecode = format!(r#""artnet": {{ "port": {port}, "host": "127.0.0.1" }}"#);
    Rig::with_manifest(
        &code,
        &format!(r#", "inputs": {{ "timecode": {{ {timecode} }} }}"#),
    )
}

fn open(rig: &Rig) -> Session {
    let session = rig.open();
    rig.wait("the code", |_| {
        !session.playback().playback.effects.is_empty()
    });
    std::thread::sleep(Duration::from_millis(300));
    session
}

fn position(session: &Session) -> f64 {
    session.playback().transport.position
}

#[test]
fn all_frame_rates_are_followed() {
    let port = port();
    let rig = rig(port);
    let session = open(&rig);
    for (i, rate) in [(0, 24), (1, 25), (2, 30), (3, 30)].into_iter().enumerate() {
        // In the first minute, as no frames are dropped in that.
        let origin = Instant::now() - Duration::from_secs(5 * i as u64);
        let now = |at: Instant| at.duration_since(origin).as_secs_f64();
        let until = Instant::now() + Duration::from_secs(4) * CI_TRIES;
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| Sender::new(port, i as u8, rate).run(origin, until, &stop));
            rig.wait("to follow", |_| {
                (position(&session) - now(Instant::now())).abs() < 0.1
            });
            rig.check_steps(Duration::from_secs(3), 1.0 / rate.1 as f64, now);
            stop.store(true, SeqCst);
        });
        rig.wait("to hold", |values| values[1] == 0);
    }
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}

#[test]
fn one_of_several_senders_is_followed() {
    let port = port();
    let rig = rig(port);
    let session = open(&rig);
    let first = Instant::now() - Duration::from_secs(10);
    let second = Instant::now() - Duration::from_secs(40);
    std::thread::scope(|scope| {
        let start = Instant::now();
        let rate = (1, 25);
        scope.spawn(move || {
            Sender::new(port, 1, rate).run(first, start + Duration::from_secs(2), &NEVER);
        });
        std::thread::sleep(Duration::from_millis(200));
        scope.spawn(move || {
            Sender::new(port, 2, rate).run(second, start + Duration::from_secs(5), &NEVER);
        });
        while start.elapsed() < Duration::from_secs(2) {
            assert!(position(&session) < 20.0);
            std::thread::sleep(Duration::from_millis(20));
        }
        // It is silent now, so the other one counts.
        rig.wait("the other", |_| position(&session) > 40.0);
        let took = start.elapsed().as_secs_f64();
        assert!((2.7..4.0).contains(&took), "{took}");
    });
}

#[test]
fn what_is_repeated_has_stopped() {
    let port = port();
    let rig = rig(port);
    let session = open(&rig);
    let sender = Sender::new(port, 0, (1, 25));
    let half = Duration::from_millis(20);
    make_current_thread_realtime(half).unwrap();
    let mut next = Instant::now();
    let mut send = |frame| {
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        sender.send(frame);
        next += half;
    };
    // Each is sent twice.
    for frame in 1000..1050 {
        send(frame);
        send(frame);
        if frame > 1010 {
            assert!(session.playback().transport.playing, "{frame}");
        }
    }
    for _ in 0..20 {
        send(1050);
    }
    std::thread::sleep(2 * half);
    let transport = session.playback().transport.clone();
    assert!(
        !transport.playing && transport.position == 42.0,
        "{transport:?}"
    );
}
