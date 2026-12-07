//! Saves the values of controls, so that they outlast the app.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use iridian_project::{STATE_FILE, SavedState};
use iridian_script::LogLevel;

use crate::{Log, controls::Controls};

const CHECK_EVERY: Duration = Duration::from_millis(100);
/// How long values must not change before they are saved.
const SETTLE: Duration = Duration::from_millis(500);
/// They are saved after this long even if they keep changing.
const MAX_DELAY: Duration = Duration::from_secs(5);

/// Saves the values of controls when they change, and when dropped.
pub struct Saver {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    /// `enabled` is whether to, for now.
    pub fn start(
        project: &Path,
        controls: Arc<Controls>,
        enabled: Arc<AtomicBool>,
        log: Arc<Log>,
        saved: SavedState,
    ) -> std::io::Result<Self> {
        let project = project.to_path_buf();
        let (stop, stopped) = mpsc::channel::<()>();
        let mut saved = saved;
        let mut failed = false;
        let mut save = {
            let controls = controls.clone();
            move || {
                let state = controls.to_save();
                if !enabled.load(SeqCst) || state == saved {
                    return;
                }
                match state.save(&project) {
                    Ok(()) => failed = false,
                    // It is tried again with the next change.
                    Err(error) if !failed => {
                        failed = true;
                        let message = format!(
                            "The values of controls could not be saved to {STATE_FILE}: {error}"
                        );
                        log.write(LogLevel::Error, message);
                    }
                    Err(_) => {}
                }
                saved = state;
            }
        };
        let run = move || {
            let mut known = controls.changes();
            // When the first and the last change happened that has not been saved.
            let mut unsaved: Option<(Instant, Instant)> = None;
            while stopped.recv_timeout(CHECK_EVERY) == Err(RecvTimeoutError::Timeout) {
                let changes = controls.changes();
                let now = Instant::now();
                if changes != known {
                    known = changes;
                    unsaved = Some((unsaved.map_or(now, |(first, _)| first), now));
                }
                if let Some((first, last)) = unsaved
                    && (now - last >= SETTLE || now - first >= MAX_DELAY)
                {
                    unsaved = None;
                    save();
                }
            }
            save();
        };
        let thread = std::thread::Builder::new()
            .name("state".into())
            .spawn(run)?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
