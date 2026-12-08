//! Runs a show in real time.

use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Sender},
    },
    time::Instant,
};

use arc_swap::{ArcSwap, ArcSwapOption};
use iridian_core::{
    Frame, ShowGraph,
    playback::{Applied, Moment, PlaybackCommand},
    transport::{AudioSample, ClockSample, TempoSample},
};
use iridian_fixtures::{Attribute, AttributeValue, AttributeValues};

use crate::{FrameLoop, FrameRate, LoopStats, Overlay, Renderer, Tick};

/// A show that the engine runs, or did.
#[derive(Default)]
pub struct RunningShow {
    pub graph: Arc<ShowGraph>,
    overlay: ArcSwapOption<Overlay>,
    attributes: ArcSwapOption<Vec<AttributeValues>>,
}

impl RunningShow {
    /// Replaces some of the show's values, from the next frame until this is called again. The engine
    /// uses the latest there is, and never waits for it.
    ///
    /// This has no effect once another show has been committed, so whatever computes the values does
    /// not have to stop first.
    pub fn set_overlay(&self, overlay: Overlay) {
        self.overlay.store(Some(Arc::new(overlay)));
    }

    /// The values of each part of each fixture, as they were last sent.
    pub fn attributes(&self) -> Arc<Vec<AttributeValues>> {
        let attributes = self.attributes.load_full();
        attributes.unwrap_or_else(|| Arc::new(vec![AttributeValues::default(); self.graph.parts]))
    }

    /// One of them. Nothing if it has none, or has not been sent yet.
    pub fn attribute(&self, part: usize, attribute: Attribute) -> Option<AttributeValue> {
        self.attributes.load().as_ref()?.get(part)?.get(attribute)
    }
}

/// Tells the engine what to do. Never waits for it.
#[derive(Clone)]
pub struct EngineCommands(Sender<Message>);

enum Message {
    Command(PlaybackCommand, Option<Applied>),
    Clock(Instant, ClockSample),
    Tempo(Instant, TempoSample),
    Audio(Instant, AudioSample),
    AudioAvailable(bool),
    LinkPeers(u64),
}

impl EngineCommands {
    /// The engine follows it before its next frame. `from` is which one it is, if it is from code.
    pub fn send(&self, command: PlaybackCommand, from: Option<Applied>) {
        // It only fails if the engine has ended.
        let _ = self.0.send(Message::Command(command, from));
    }

    /// A clock that the transport may follow has said where it is.
    pub fn clock(&self, at: Instant, sample: ClockSample) {
        let _ = self.0.send(Message::Clock(at, sample));
    }

    /// Something that the tempo may follow has said what it is.
    pub fn tempo(&self, at: Instant, sample: TempoSample) {
        let _ = self.0.send(Message::Tempo(at, sample));
    }

    /// Audio says what is heard, or is about to be.
    pub fn audio(&self, at: Instant, sample: AudioSample) {
        let _ = self.0.send(Message::Audio(at, sample));
    }

    /// How many other apps there are that use Ableton Link.
    pub fn link_peers(&self, peers: u64) {
        let _ = self.0.send(Message::LinkPeers(peers));
    }

    /// Whether audio can be played, so that the transport can wait for it.
    pub fn audio_available(&self, available: bool) {
        let _ = self.0.send(Message::AudioAvailable(available));
    }
}

struct Shared {
    show: ArcSwap<RunningShow>,
    frame: ArcSwap<Frame>,
    blackout: AtomicBool,
}

/// Computes frames on a real-time thread, until dropped. Starts with an empty show.
pub struct Engine {
    shared: Arc<Shared>,
    epoch: Instant,
    frames: FrameLoop,
    commands: EngineCommands,
    /// Kept so that the engine thread is not the one to free it.
    previous: Mutex<Option<Arc<RunningShow>>>,
}

impl Engine {
    /// Calls `publish` with every frame, on the engine's thread, with its tick, and with what is known of
    /// the next one. It must not block.
    pub fn start(
        rate: FrameRate,
        publish: impl Fn(Arc<Frame>, Tick, Moment) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            show: ArcSwap::default(),
            frame: ArcSwap::default(),
            blackout: AtomicBool::new(false),
        });
        let (commands, queue) = mpsc::channel();
        let epoch = Instant::now();
        let mut renderer = Renderer::new();
        let mut spare = Vec::new();
        let frames = FrameLoop::start_from(epoch, rate, {
            let shared = shared.clone();
            move |tick| {
                // Before the show, as they can be meant for a new one.
                let messages: Vec<_> = queue.try_iter().collect();
                // Read once, so that a frame never mixes two versions of the show.
                let show = shared.show.load();
                for message in &messages {
                    match message {
                        Message::Command(command, from) => {
                            renderer.execute(&show.graph, command, *from, tick.time);
                        }
                        Message::Tempo(at, sample) => {
                            let at = at.saturating_duration_since(epoch);
                            renderer.receive_tempo(at.as_secs_f64(), sample);
                        }
                        Message::Audio(at, sample) => {
                            let at = at.saturating_duration_since(epoch);
                            renderer.receive_audio(at.as_secs_f64(), sample);
                        }
                        Message::LinkPeers(peers) => renderer.set_link_peers(*peers),
                        Message::AudioAvailable(available) => {
                            renderer.set_audio_available(*available);
                        }
                        Message::Clock(at, sample) => {
                            let at = at.saturating_duration_since(epoch);
                            renderer.receive_clock(at.as_secs_f64(), sample);
                        }
                    }
                }
                renderer.set_blackout(shared.blackout.load(Relaxed));
                let overlay = show.overlay.load();
                let overlay = overlay.as_ref().map_or(&[][..], |overlay| overlay);
                let frame = Arc::new(renderer.render(&show.graph, overlay, tick));
                let mut attributes = std::mem::take(&mut spare);
                attributes.clear();
                attributes.extend_from_slice(renderer.attributes());
                // Used again, unless someone is still looking at it.
                let before = show.attributes.swap(Some(Arc::new(attributes)));
                spare = before.and_then(Arc::into_inner).unwrap_or_default();
                shared.frame.store(frame.clone());
                publish(frame, tick, renderer.moment(&show.graph, tick.next));
            }
        })?;
        Ok(Self {
            shared,
            epoch,
            frames,
            commands: EngineCommands(commands),
            previous: Mutex::default(),
        })
    }

    /// Replaces the show, from the start of the next frame.
    pub fn commit(&self, show: ShowGraph) -> Arc<RunningShow> {
        let show = Arc::new(RunningShow {
            graph: Arc::new(show),
            overlay: ArcSwapOption::empty(),
            attributes: ArcSwapOption::empty(),
        });
        let previous = self.shared.show.swap(show.clone());
        *self.previous.lock().unwrap() = Some(previous);
        show
    }

    /// The show that is running.
    pub fn show(&self) -> Arc<RunningShow> {
        self.shared.show.load_full()
    }

    /// What to tell it what to do with.
    pub fn commands(&self) -> EngineCommands {
        self.commands.clone()
    }

    /// When its clock was 0.
    pub fn epoch(&self) -> Instant {
        self.epoch
    }

    /// The latest frame.
    pub fn frame(&self) -> Arc<Frame> {
        self.shared.frame.load_full()
    }

    pub fn blackout(&self) -> bool {
        self.shared.blackout.load(Relaxed)
    }

    /// While on, every channel is zero.
    pub fn set_blackout(&self, on: bool) {
        self.shared.blackout.store(on, Relaxed);
    }

    pub fn set_rate(&self, rate: FrameRate) {
        self.frames.set_rate(rate);
    }

    pub fn rate(&self) -> FrameRate {
        self.frames.rate()
    }

    pub fn stats(&self) -> LoopStats {
        self.frames.stats()
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use iridian_core::{Place, UniverseId, graph::PlacedWrite, show::Value};

    use super::*;

    /// A show that sets the first two channels of two universes to the same value.
    fn show(value: u8) -> ShowGraph {
        let mut show = ShowGraph::default();
        for (number, (universe, index)) in [(1, 0), (1, 1), (2, 0), (2, 1)].into_iter().enumerate()
        {
            let universe = UniverseId::new(universe).unwrap();
            show.writes.push(PlacedWrite {
                number,
                place: Place::Channel(universe, index),
                value: Value::Channel(value),
            });
        }
        show
    }

    #[test]
    fn a_commit_takes_effect_all_at_once() {
        let (tx, rx) = mpsc::channel();
        let rate = FrameRate::new(200.0).unwrap();
        let engine = Engine::start(rate, move |frame, _, _| drop(tx.send(frame))).unwrap();
        for value in 1..=100 {
            engine.commit(show(value));
            std::thread::sleep(Duration::from_millis(3));
        }
        std::thread::sleep(Duration::from_millis(50));
        let last = engine.frame();
        drop(engine);
        assert_eq!(last.universes[0].slots[0], 100);

        let mut previous = 0;
        for frame in rx {
            let values = frame.universes.iter().flat_map(|u| &u.slots[..2]);
            let values: Vec<u8> = values.copied().collect();
            let value = values.first().copied().unwrap_or(0);
            assert!(values.iter().all(|v| *v == value), "{values:?}");
            assert!(value >= previous);
            previous = value;
        }
        assert_eq!(previous, 100);
    }
}
