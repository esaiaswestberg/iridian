//! Enttec Open DMX and other plain serial adapters, which send exactly the bytes they get. The
//! computer has to time everything else.

use std::{
    io::{self, Write},
    thread::sleep,
    time::{Duration, Instant},
};

use iridian_core::Slots;
use serialport::{ClearBuffer, SerialPort, StopBits};

use super::{Link, WRITE_TIMEOUT};
use crate::OutputError;

/// What marks the start of a frame: the line is low, and then high. DMX sets a minimum of 92 and
/// 12 µs, and allows up to a second.
const BREAK: Duration = Duration::from_micros(120);
const MARK_AFTER_BREAK: Duration = Duration::from_micros(20);
/// A byte is 11 bits of 4 µs: a start bit, 8 of data and two stop bits.
const BYTE: Duration = Duration::from_micros(44);
/// How much longer to wait for the last bytes, on their way through USB and the adapter's buffer.
const MARGIN: Duration = Duration::from_millis(2);

/// The line that the adapter drives.
trait Line: Send {
    fn set_break(&mut self, on: bool) -> io::Result<()>;
    /// Sends bytes, and waits until the system has passed them on.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
}

struct SerialLine(Box<dyn SerialPort>);

impl Line for SerialLine {
    fn set_break(&mut self, on: bool) -> io::Result<()> {
        match on {
            true => self.0.set_break()?,
            false => self.0.clear_break()?,
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)?;
        self.0.flush()
    }
}

impl Drop for SerialLine {
    fn drop(&mut self) {
        // Closing would otherwise wait for an adapter that is stuck.
        let _ = self.0.clear(ClearBuffer::All);
    }
}

pub(super) struct OpenLink {
    line: Box<dyn Line>,
    /// When the last frame is out.
    done: Instant,
}

impl OpenLink {
    pub fn open(path: &str) -> Result<Self, OutputError> {
        let open = || {
            let mut port = serialport::new(path, 250_000)
                .stop_bits(StopBits::Two)
                .timeout(WRITE_TIMEOUT)
                .open()?;
            // Some adapters only drive the line while this is off.
            port.write_request_to_send(false)?;
            Ok(port)
        };
        let port = open().map_err(|e: serialport::Error| OutputError(format!("{path}: {e}")))?;
        Ok(Self::new(SerialLine(port)))
    }

    fn new(line: impl Line + 'static) -> Self {
        Self {
            line: Box::new(line),
            done: Instant::now(),
        }
    }
}

impl Link for OpenLink {
    fn send(&mut self, ports: &[Option<&Slots>]) -> Result<(), OutputError> {
        let Some(slots) = ports.first().copied().flatten() else {
            return Ok(());
        };
        // A break before that would cut it off.
        sleep(self.done.saturating_duration_since(Instant::now()));
        self.line.set_break(true)?;
        sleep(BREAK);
        self.line.set_break(false)?;
        sleep(MARK_AFTER_BREAK);

        let mut bytes = [0; 513];
        bytes[1..].copy_from_slice(slots);
        let started = Instant::now();
        self.line.write(&bytes)?;
        // The system may have passed on the bytes before the adapter has sent them.
        self.done = started + BYTE * bytes.len() as u32 + MARGIN;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Event {
        Break(bool),
        Bytes(Vec<u8>),
    }

    #[derive(Clone, Default)]
    struct FakeLine(Arc<Mutex<Vec<(Event, Instant)>>>);

    impl Line for FakeLine {
        fn set_break(&mut self, on: bool) -> io::Result<()> {
            self.0
                .lock()
                .unwrap()
                .push((Event::Break(on), Instant::now()));
            Ok(())
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            let event = Event::Bytes(bytes.to_vec());
            self.0.lock().unwrap().push((event, Instant::now()));
            Ok(())
        }
    }

    #[test]
    fn each_frame_starts_with_a_break_and_does_not_cut_off_the_last() {
        let line = FakeLine::default();
        let mut link = OpenLink::new(line.clone());
        let slots: Slots = std::array::from_fn(|i| i as u8);
        for _ in 0..3 {
            link.send(&[Some(&slots)]).unwrap();
        }
        link.send(&[None]).unwrap();

        let events = line.0.lock().unwrap();
        assert_eq!(events.len(), 9);
        let mut expected = vec![0];
        expected.extend(slots);
        for frame in events.chunks(3) {
            assert_eq!(frame[0].0, Event::Break(true));
            assert_eq!(frame[1].0, Event::Break(false));
            assert_eq!(frame[2].0, Event::Bytes(expected.clone()));
            assert!(frame[1].1 - frame[0].1 >= Duration::from_micros(92));
            assert!(frame[2].1 - frame[1].1 >= Duration::from_micros(12));
        }
        for pair in events.windows(2) {
            if pair[1].0 == Event::Break(true) {
                assert!(pair[1].1 - pair[0].1 >= BYTE * 513);
            }
        }
    }
}
