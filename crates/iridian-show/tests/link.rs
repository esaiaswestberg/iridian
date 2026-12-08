//! Ableton Link, on loopback. Others on the network must not notice.

mod common;

use std::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    time::{Duration, Instant},
};

use common::Rig;
use iridian_core::playback::PlaybackCommand;
use rusty_link::{AblLink, SessionState};

static CALLS: AtomicUsize = AtomicUsize::new(0);

/// Link uses all networks that this says there are, which is only this computer. As it is part of the
/// same program, this comes before what macOS has.
///
/// # Safety
///
/// As what macOS has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getifaddrs(list: *mut *mut libc::ifaddrs) -> i32 {
    type Function = unsafe extern "C" fn(*mut *mut libc::ifaddrs) -> i32;
    CALLS.fetch_add(1, SeqCst);
    unsafe {
        let real = libc::dlsym(libc::RTLD_NEXT, c"getifaddrs".as_ptr());
        let real: Function = std::mem::transmute(real);
        let result = real(list);
        let mut next = if result == 0 { *list } else { return result };
        while let Some(interface) = next.as_mut() {
            if CStr::from_ptr(interface.ifa_name) != c"lo0" {
                interface.ifa_addr = std::ptr::null_mut();
            }
            next = interface.ifa_next;
        }
        result
    }
}

static OFFLINE: AtomicBool = AtomicBool::new(false);

/// Where Link sends to, to find others.
const PORT: u16 = 20808;

/// Fails while offline, as it does without a network or if macOS does not allow it.
///
/// # Safety
///
/// As what macOS has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sendto(
    socket: i32,
    data: *const libc::c_void,
    len: usize,
    flags: i32,
    to: *const libc::sockaddr,
    to_len: libc::socklen_t,
) -> isize {
    type Function = unsafe extern "C" fn(
        i32,
        *const libc::c_void,
        usize,
        i32,
        *const libc::sockaddr,
        libc::socklen_t,
    ) -> isize;
    unsafe {
        // It is in the same place with IPv6.
        let port = || u16::from_be((*to.cast::<libc::sockaddr_in>()).sin_port);
        if OFFLINE.load(SeqCst) && !to.is_null() && port() == PORT {
            *libc::__error() = libc::EHOSTUNREACH;
            return -1;
        }
        let real = libc::dlsym(libc::RTLD_NEXT, c"sendto".as_ptr());
        let real: Function = std::mem::transmute(real);
        real(socket, data, len, flags, to, to_len)
    }
}

/// Which addresses this program has UDP sockets on.
fn addresses() -> Vec<String> {
    let id = std::process::id().to_string();
    let mut command = std::process::Command::new("/usr/sbin/lsof");
    let output = command
        .args(["-a", "-nP", "-iUDP", "-Fn", "-p", &id])
        .output();
    let text = String::from_utf8(output.unwrap().stdout).unwrap();
    let names = text.lines().filter_map(|line| line.strip_prefix('n'));
    names.map(Into::into).collect()
}

/// Another app.
struct Peer {
    link: AblLink,
    state: SessionState,
}

impl Peer {
    fn new(bpm: f64) -> Self {
        let link = AblLink::new(bpm);
        link.enable(true);
        Self {
            link,
            state: SessionState::new(),
        }
    }

    fn set_bpm(&mut self, bpm: f64) {
        self.link.capture_app_session_state(&mut self.state);
        self.state.set_tempo(bpm, self.link.clock_micros());
        self.link.commit_app_session_state(&self.state);
    }

    fn bpm(&mut self) -> f64 {
        self.link.capture_app_session_state(&mut self.state);
        self.state.tempo()
    }

    /// Where in four beats it is.
    fn phase(&mut self) -> f64 {
        self.link.capture_app_session_state(&mut self.state);
        self.state.phase_at_time(self.link.clock_micros(), 4.0)
    }
}

#[test]
fn the_tempo_follows_link() {
    let code = "sdk.tempo.source = 'link'
a.dimmer.set(() => sdk.tempo.bpm / 255)
b.dimmer.set(() => sdk.tempo.link.peers.value / 255)";
    let mut peer = Peer::new(140.0);
    std::thread::sleep(Duration::from_secs(1));
    assert!(CALLS.load(SeqCst) > 0);
    for address in addresses() {
        let local = ["127.0.0.1", "[fe80:1::1]", "[fe80::1", "*:20808"];
        let local = local.iter().any(|start| address.starts_with(start));
        assert!(local, "{address}");
    }
    let rig = Rig::new(code);
    let session = rig.open();
    rig.wait("the other app", |values| values == [140, 1, 0]);
    std::thread::sleep(Duration::from_secs(1));

    let check = |peer: &mut Peer| {
        let mut off = Vec::new();
        for _ in 0..100 {
            let (moment, phase) = (session.playback(), peer.phase());
            let beats = (moment.beat - phase).rem_euclid(4.0);
            let beats = if beats > 2.0 { beats - 4.0 } else { beats };
            off.push(beats * 60.0 / moment.bpm);
            std::thread::sleep(Duration::from_millis(13));
        }
        off.sort_by(f64::total_cmp);
        // It is that of the next frame.
        let usually = off[off.len() / 2];
        assert!((-0.005..0.03).contains(&usually), "{usually}");
    };
    check(&mut peer);
    peer.set_bpm(100.0);
    rig.wait("the new tempo", |values| values[0] == 100);
    check(&mut peer);
    // Others do not have to follow this one.
    session.play(PlaybackCommand::Bpm { bpm: 60.0 });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(session.playback().bpm.round(), 100.0);
    assert_eq!(peer.bpm().round(), 100.0);

    // Without a network, everything else goes on.
    OFFLINE.store(true, SeqCst);
    rig.wait("to be offline", |values| values[1] == 0);
    assert_eq!(session.playback().bpm.round(), 100.0);
    // Not even starting is a problem.
    let offline = Peer::new(90.0);
    std::thread::sleep(Duration::from_secs(1));
    drop(offline);
    OFFLINE.store(false, SeqCst);
    rig.wait("to be back", |values| values[1] == 1);
    check(&mut peer);

    // When nobody is there any more, it goes on by itself.
    drop(peer);
    rig.wait("to be alone", |values| values == [100, 0, 0]);
    std::thread::sleep(Duration::from_millis(1500));
    session.play(PlaybackCommand::Bpm { bpm: 60.0 });
    rig.wait("another tempo", |values| values[0] == 60);
    // What comes later joins in.
    let mut late = Peer::new(150.0);
    rig.wait("the next app", |values| values[1] == 1);
    let start = Instant::now();
    while late.bpm().round() != 60.0 {
        assert!(start.elapsed() < Duration::from_secs(10), "{}", late.bpm());
        std::thread::sleep(Duration::from_millis(20));
    }
    check(&mut late);
    assert!(rig.errors().is_empty(), "{:?}", rig.errors());
}
