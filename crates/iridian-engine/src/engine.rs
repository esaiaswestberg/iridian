//! Runs a show in real time.

use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use arc_swap::{ArcSwap, ArcSwapOption};
use iridian_core::{Frame, ShowGraph};
use iridian_fixtures::AttributeValues;

use crate::{FrameLoop, FrameRate, LoopStats, Overlay, Renderer, Tick, render::overlay_attributes};

/// A show that the engine runs, or did.
#[derive(Default)]
pub struct RunningShow {
    pub graph: Arc<ShowGraph>,
    overlay: ArcSwapOption<Overlay>,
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

    /// The values that replace the show's own.
    pub fn overlay(&self) -> Arc<Overlay> {
        self.overlay.load_full().unwrap_or_default()
    }

    /// The values of each part of each fixture, as they are now.
    pub fn attributes(&self) -> Vec<AttributeValues> {
        let mut attributes = self.graph.base.attributes.clone();
        overlay_attributes(&mut attributes, &self.overlay());
        attributes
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
    frames: FrameLoop,
    /// Kept so that the engine thread is not the one to free it.
    previous: Mutex<Option<Arc<RunningShow>>>,
}

impl Engine {
    /// Calls `publish` with every frame, on the engine's thread, and with its tick. It must not block.
    pub fn start(
        rate: FrameRate,
        publish: impl Fn(Arc<Frame>, Tick) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            show: ArcSwap::default(),
            frame: ArcSwap::default(),
            blackout: AtomicBool::new(false),
        });
        let mut renderer = Renderer::new();
        let frames = FrameLoop::start(rate, {
            let shared = shared.clone();
            move |tick| {
                // Read once, so that a frame never mixes two versions of the show.
                let show = shared.show.load();
                renderer.set_blackout(shared.blackout.load(Relaxed));
                let overlay = show.overlay.load();
                let overlay = overlay.as_ref().map_or(&[][..], |overlay| overlay);
                let frame = Arc::new(renderer.render(&show.graph, overlay, tick));
                shared.frame.store(frame.clone());
                publish(frame, tick);
            }
        })?;
        Ok(Self {
            shared,
            frames,
            previous: Mutex::default(),
        })
    }

    /// Replaces the show, from the start of the next frame.
    pub fn commit(&self, show: ShowGraph) -> Arc<RunningShow> {
        let show = Arc::new(RunningShow {
            graph: Arc::new(show),
            overlay: ArcSwapOption::empty(),
        });
        let previous = self.shared.show.swap(show.clone());
        *self.previous.lock().unwrap() = Some(previous);
        show
    }

    /// The show that is running.
    pub fn show(&self) -> Arc<RunningShow> {
        self.shared.show.load_full()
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
    use std::{collections::BTreeMap, sync::mpsc, time::Duration};

    use iridian_core::UniverseId;

    use super::*;

    /// A show that sets the first two channels of two universes to the same value.
    fn show(value: u8) -> ShowGraph {
        let mut show = ShowGraph::default();
        for universe in [1, 2] {
            let channels = BTreeMap::from([(0, value), (1, value)]);
            let universe = UniverseId::new(universe).unwrap();
            show.base.raw.insert(universe, channels);
        }
        show
    }

    #[test]
    fn a_commit_takes_effect_all_at_once() {
        let (tx, rx) = mpsc::channel();
        let rate = FrameRate::new(200.0).unwrap();
        let engine = Engine::start(rate, move |frame, _| drop(tx.send(frame))).unwrap();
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
