//! Hands frames from the engine to an output thread.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

use arc_swap::ArcSwapOption;
use iridian_core::Frame;

/// A queue of one, in which a newer frame replaces one that has not been taken. Putting a frame in
/// never blocks.
#[derive(Default)]
pub struct Mailbox {
    frame: ArcSwapOption<Frame>,
    closed: AtomicBool,
    reader: OnceLock<Thread>,
}

pub enum Mail {
    Frame(Arc<Frame>),
    Nothing,
    Closed,
}

impl Mailbox {
    pub fn put(&self, frame: Arc<Frame>) {
        self.frame.store(Some(frame));
        self.wake();
    }

    pub fn close(&self) {
        self.closed.store(true, SeqCst);
        self.wake();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(SeqCst)
    }

    fn wake(&self) {
        if let Some(thread) = self.reader.get() {
            thread.unpark();
        }
    }

    /// Waits for a frame. Must always be called on the same thread.
    pub fn take(&self, timeout: Duration) -> Mail {
        self.reader.get_or_init(thread::current);
        let deadline = Instant::now() + timeout;
        loop {
            if self.closed.load(SeqCst) {
                return Mail::Closed;
            }
            if let Some(frame) = self.frame.swap(None) {
                return Mail::Frame(frame);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Mail::Nothing;
            }
            thread::park_timeout(left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn frame(number: u64) -> Arc<Frame> {
        Arc::new(Frame {
            number,
            ..Default::default()
        })
    }

    #[test]
    fn the_latest_frame_wins() {
        let mailbox = Mailbox::default();
        for number in 1..=3 {
            mailbox.put(frame(number));
        }
        assert!(matches!(mailbox.take(MS), Mail::Frame(f) if f.number == 3));
        assert!(matches!(mailbox.take(MS), Mail::Nothing));
    }

    #[test]
    fn a_waiting_reader_is_woken() {
        let mailbox = Arc::new(Mailbox::default());
        let reader = thread::spawn({
            let mailbox = mailbox.clone();
            move || {
                let start = Instant::now();
                assert!(matches!(mailbox.take(5000 * MS), Mail::Frame(_)));
                assert!(matches!(mailbox.take(5000 * MS), Mail::Closed));
                start.elapsed()
            }
        });
        thread::sleep(20 * MS);
        mailbox.put(frame(1));
        thread::sleep(20 * MS);
        mailbox.close();
        assert!(reader.join().unwrap() < 4000 * MS);
    }
}
