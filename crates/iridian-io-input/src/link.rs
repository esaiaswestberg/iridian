//! Ableton Link, which keeps the beat together with other apps on the network.

use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use rusty_link::{AblLink, SessionState};

const INTERVAL: Duration = Duration::from_millis(20);

/// What all apps have agreed on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkState {
    pub at: Instant,
    /// How many other apps there are.
    pub peers: u64,
    pub bpm: f64,
    pub beat: f64,
}

/// Takes part until dropped. As long as there are others, this only follows.
pub struct Link {
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Link {
    /// `quantum` is how many beats there are in what all apps start at the same time, such as a bar.
    /// `bpm` is the tempo until there are others.
    pub fn start(
        quantum: impl Fn() -> f64 + Send + 'static,
        bpm: impl Fn() -> f64 + Send + 'static,
        on_state: impl Fn(LinkState) + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("link".into())
            .spawn(move || {
                let link = AblLink::new(bpm());
                let mut state = SessionState::new();
                link.enable(true);
                while stopped.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                    let peers = link.num_peers();
                    link.capture_app_session_state(&mut state);
                    let (at, time) = (Instant::now(), link.clock_micros());
                    if peers == 0 && state.tempo() != bpm() {
                        state.set_tempo(bpm(), time);
                        link.commit_app_session_state(&state);
                    }
                    on_state(LinkState {
                        at,
                        peers,
                        bpm: state.tempo(),
                        beat: state.beat_at_time(time, quantum()),
                    });
                }
                link.enable(false);
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
