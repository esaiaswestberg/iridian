//! Runs each driver on its own thread, so that a slow or broken device affects nothing else.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use arc_swap::ArcSwap;
use iridian_core::Frame;

use crate::{
    OutputDriver, OutputError,
    mailbox::{Mail, Mailbox},
    rdm::Gate,
};

/// How often the status is refreshed.
const STATUS_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputState {
    /// No frame has been sent yet, or the show uses none of this output's universes.
    #[default]
    Idle,
    /// The last frame was sent.
    Connected,
    /// The last frame could not be sent.
    Failing,
    Disabled,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputStatus {
    pub state: OutputState,
    /// Frames sent per second.
    pub fps: f32,
    /// Frames that could not be sent, since the output was created.
    pub errors: u64,
    pub last_error: Option<String>,
}

struct Shared {
    mailbox: Mailbox,
    enabled: AtomicBool,
    /// Whether any output may send, shared by all of them.
    all_enabled: Arc<AtomicBool>,
    status: Mutex<OutputStatus>,
}

/// A driver running on its own thread. Stops when dropped.
pub struct Output {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Output {
    pub fn status(&self) -> OutputStatus {
        self.shared.status.lock().unwrap().clone()
    }

    pub fn enabled(&self) -> bool {
        self.shared.enabled.load(Relaxed)
    }

    /// A disabled output sends nothing at all, which is not the same as sending zeros.
    pub fn set_enabled(&self, enabled: bool) {
        self.shared.enabled.store(enabled, Relaxed);
    }
}

impl Output {
    /// Says whether it may send, also after it has been dropped.
    pub fn gate(&self) -> Gate {
        let shared = self.shared.clone();
        Arc::new(move || {
            shared.enabled.load(Relaxed)
                && shared.all_enabled.load(Relaxed)
                && !shared.mailbox.is_closed()
        })
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.shared.mailbox.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// All outputs of a show.
pub struct Outputs {
    running: ArcSwap<Vec<Arc<Shared>>>,
    /// Held while changing `running`.
    changing: Mutex<()>,
    enabled: Arc<AtomicBool>,
    /// What each thread does first.
    prepare: fn(),
}

impl Default for Outputs {
    fn default() -> Self {
        Self {
            running: Default::default(),
            changing: Default::default(),
            enabled: Arc::new(AtomicBool::new(true)),
            prepare: || {},
        }
    }
}

impl Outputs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Calls `prepare` on the thread of each output, to have the system run it on time.
    pub fn with_threads(prepare: fn()) -> Self {
        Self {
            prepare,
            ..Self::default()
        }
    }

    /// Starts sending frames with `driver`, until the returned output is dropped.
    pub fn start(
        &self,
        name: &str,
        enabled: bool,
        driver: impl OutputDriver + 'static,
    ) -> io::Result<Output> {
        let shared = Arc::new(Shared {
            mailbox: Mailbox::default(),
            enabled: AtomicBool::new(enabled),
            all_enabled: self.enabled.clone(),
            status: Mutex::default(),
        });
        let thread = std::thread::Builder::new()
            .name(format!("output {name}"))
            .spawn({
                let shared = shared.clone();
                let prepare = self.prepare;
                move || {
                    raise_thread_priority();
                    prepare();
                    run(&shared, driver)
                }
            })?;
        let _changing = self.changing.lock().unwrap();
        let mut running = self.live();
        running.push(shared.clone());
        self.running.store(Arc::new(running));
        Ok(Output {
            shared,
            thread: Some(thread),
        })
    }

    /// Hands a frame to every output, without waiting for any of them.
    pub fn publish(&self, frame: Arc<Frame>) {
        for output in self.running.load().iter() {
            output.mailbox.put(frame.clone());
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Relaxed)
    }

    /// Enables or disables all outputs at once. Those disabled individually stay so.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Relaxed);
    }

    /// The outputs that have not been dropped.
    fn live(&self) -> Vec<Arc<Shared>> {
        let running = self.running.load();
        let live = running.iter().filter(|o| !o.mailbox.is_closed());
        live.cloned().collect()
    }
}

fn run(shared: &Shared, mut driver: impl OutputDriver) {
    let mut status = OutputStatus::default();
    let mut sending = false;
    let (mut sent, mut counting_since) = (0u32, Instant::now());
    loop {
        let mail = shared.mailbox.take(STATUS_INTERVAL);
        let closed = matches!(mail, Mail::Closed);
        let enabled = !closed && shared.enabled.load(Relaxed) && shared.all_enabled.load(Relaxed);

        let previous = status.state;
        if !enabled {
            if sending {
                guarded(|| {
                    driver.stop();
                    Ok(())
                })
                .ok();
                sending = false;
            }
            status.state = OutputState::Disabled;
        } else if let Mail::Frame(frame) = &mail {
            if !driver
                .universes()
                .iter()
                .any(|id| frame.universe(*id).is_some())
            {
                status.state = OutputState::Idle;
            } else {
                sending = true;
                match guarded(|| driver.send(frame)) {
                    Ok(()) => {
                        sent += 1;
                        status.state = OutputState::Connected;
                    }
                    Err(error) => {
                        status.state = OutputState::Failing;
                        status.errors += 1;
                        status.last_error = Some(error.to_string());
                    }
                }
            }
        } else if status.state == OutputState::Disabled {
            status.state = OutputState::Idle;
        }
        if closed {
            return;
        }
        if enabled && matches!(mail, Mail::Frame(_)) {
            let after_frame = || {
                driver.after_frame();
                Ok(())
            };
            guarded(after_frame).ok();
        }

        let counted = counting_since.elapsed();
        if counted >= STATUS_INTERVAL {
            status.fps = sent as f32 / counted.as_secs_f32();
            (sent, counting_since) = (0, Instant::now());
        }
        if counted >= STATUS_INTERVAL || status.state != previous {
            *shared.status.lock().unwrap() = status.clone();
        }
    }
}

/// Turns a panic in a driver into an error.
fn guarded(f: impl FnOnce() -> Result<(), OutputError>) -> Result<(), OutputError> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(OutputError("the output driver crashed".into())))
}

/// Tells the system that this thread's work is urgent.
fn raise_thread_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: only affects the current thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use iridian_core::{UniverseFrame, UniverseId};

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[derive(Debug, PartialEq)]
    enum Event {
        Sent(u64),
        Stopped,
    }

    struct TestDriver<F> {
        events: mpsc::Sender<Event>,
        universes: Vec<UniverseId>,
        on_send: F,
    }

    impl<F: FnMut(u64) -> Result<(), OutputError> + Send> OutputDriver for TestDriver<F> {
        fn universes(&self) -> &[UniverseId] {
            &self.universes
        }

        fn send(&mut self, frame: &Frame) -> Result<(), OutputError> {
            (self.on_send)(frame.number)?;
            self.events.send(Event::Sent(frame.number)).unwrap();
            Ok(())
        }

        fn stop(&mut self) {
            self.events.send(Event::Stopped).unwrap();
        }
    }

    fn driver<F>(on_send: F) -> (TestDriver<F>, mpsc::Receiver<Event>) {
        let (events, rx) = mpsc::channel();
        let universes = vec![UniverseId::new(1).unwrap()];
        let driver = TestDriver {
            events,
            universes,
            on_send,
        };
        (driver, rx)
    }

    fn frame(number: u64, universe: u32) -> Arc<Frame> {
        Arc::new(Frame {
            number,
            universes: vec![UniverseFrame {
                id: UniverseId::new(universe).unwrap(),
                slots: Arc::new([0; 512]),
                changed_in: 0,
            }],
            ..Default::default()
        })
    }

    fn next(rx: &mpsc::Receiver<Event>) -> Event {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    /// Waits for a state, as status is updated after the driver returns.
    fn wait_for(output: &Output, state: OutputState) {
        for _ in 0..500 {
            if output.status().state == state {
                return;
            }
            std::thread::sleep(10 * MS);
        }
        panic!("{:?} never became {state:?}", output.status());
    }

    #[test]
    fn frames_reach_the_driver() {
        let outputs = Outputs::new();
        let (driver, rx) = driver(|_| Ok(()));
        let output = outputs.start("test", true, driver).unwrap();
        outputs.publish(frame(1, 1));
        assert_eq!(next(&rx), Event::Sent(1));
        wait_for(&output, OutputState::Connected);
        drop(output);
        assert_eq!(next(&rx), Event::Stopped);
    }

    #[test]
    fn a_frame_without_the_outputs_universes_is_not_sent() {
        let outputs = Outputs::new();
        let (driver, rx) = driver(|_| Ok(()));
        let output = outputs.start("test", true, driver).unwrap();
        outputs.publish(frame(1, 2));
        wait_for(&output, OutputState::Idle);
        assert!(rx.recv_timeout(50 * MS).is_err());
    }

    #[test]
    fn a_stuck_driver_does_not_hold_up_the_others() {
        let outputs = Outputs::new();
        let (unblock, blocked) = mpsc::channel::<()>();
        let (stuck, stuck_rx) = driver(move |_| {
            blocked.recv().ok();
            Ok(())
        });
        let (fine, fine_rx) = driver(|_| Ok(()));
        let _stuck = outputs.start("stuck", true, stuck).unwrap();
        let _fine = outputs.start("fine", true, fine).unwrap();
        for number in 1..=5 {
            outputs.publish(frame(number, 1));
            assert_eq!(next(&fine_rx), Event::Sent(number));
        }
        drop(unblock);
        // It got stuck on whichever frame was the latest when its thread started. Of those that went by meanwhile, it gets only
        // the latest.
        let mut last = next(&stuck_rx);
        if last != Event::Sent(5) {
            last = next(&stuck_rx);
        }
        assert_eq!(last, Event::Sent(5));
    }

    #[test]
    fn errors_and_panics_are_reported_and_sending_continues() {
        let outputs = Outputs::new();
        let (driver, rx) = driver(|number| match number {
            1 => Err(OutputError("cable fell out".into())),
            2 => panic!("expected in this test"),
            _ => Ok(()),
        });
        let output = outputs.start("test", true, driver).unwrap();
        outputs.publish(frame(1, 1));
        wait_for(&output, OutputState::Failing);
        assert_eq!(
            output.status().last_error.as_deref(),
            Some("cable fell out")
        );
        outputs.publish(frame(2, 1));
        std::thread::sleep(50 * MS);
        outputs.publish(frame(3, 1));
        assert_eq!(next(&rx), Event::Sent(3));
        wait_for(&output, OutputState::Connected);
        assert_eq!(output.status().errors, 2);
    }

    #[test]
    fn disabling_stops_sending() {
        let outputs = Outputs::new();
        let (driver, rx) = driver(|_| Ok(()));
        let output = outputs.start("test", true, driver).unwrap();
        outputs.publish(frame(1, 1));
        assert_eq!(next(&rx), Event::Sent(1));

        output.set_enabled(false);
        outputs.publish(frame(2, 1));
        assert_eq!(next(&rx), Event::Stopped);
        wait_for(&output, OutputState::Disabled);

        output.set_enabled(true);
        outputs.set_enabled(false);
        outputs.publish(frame(3, 1));
        assert!(rx.recv_timeout(50 * MS).is_err());

        outputs.set_enabled(true);
        outputs.publish(frame(4, 1));
        assert_eq!(next(&rx), Event::Sent(4));
    }
}
