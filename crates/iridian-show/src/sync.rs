//! What the tempo and the transport can follow.

use std::{
    io,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use iridian_core::{
    playback::Moment,
    timecode::{Timecode, TimecodeRate},
    transport::{ClockSample, ClockSource, TempoSample, TempoSource, TransportConfig},
};
use iridian_engine::EngineCommands;
use iridian_io_input::midi::{
    ClockTempo, Listener, Matcher, MidiClock, MidiTimecode, TimecodeFound, TimecodeParts,
};
use iridian_project::InputsConfig;
use iridian_script::LogLevel;

use crate::{Log, inputs};

/// How often to find out what is followed.
const INTERVAL: Duration = Duration::from_millis(50);

/// A source that says nothing for this long may be replaced by another.
const SILENCE: Duration = Duration::from_secs(1);

/// What decides which sources are needed.
pub struct Situation {
    pub moment: Arc<Moment>,
    /// What the code says.
    pub transport: TransportConfig,
    /// What the manifest says.
    pub inputs: InputsConfig,
}

/// Connects to whatever is followed, until dropped.
pub struct Sync {
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Sync {
    pub fn start(
        commands: EngineCommands,
        log: Arc<Log>,
        situation: impl Fn() -> Option<Situation> + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let mut sources = Sources {
            commands,
            log,
            midi_clock: Slot::default(),
            mtc: Slot::default(),
        };
        let thread = std::thread::Builder::new()
            .name("sync".into())
            .spawn(move || {
                while stopped.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                    match situation() {
                        Some(situation) => sources.update(&situation),
                        None => return,
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Something that is connected as long as it is needed.
struct Slot<C, T> {
    /// Which it is. Nothing if it is not needed.
    config: Option<C>,
    /// Nothing if that did not work.
    running: Option<T>,
}

impl<C, T> Default for Slot<C, T> {
    fn default() -> Self {
        Self {
            config: None,
            running: None,
        }
    }
}

impl<C: PartialEq, T> Slot<C, T> {
    fn update(&mut self, wanted: Option<C>, start: impl FnOnce(&C) -> Option<T>) {
        if self.config != wanted {
            // The next one may need what it uses.
            self.running = None;
            self.running = wanted.as_ref().and_then(start);
            self.config = wanted;
        }
    }
}

struct Sources {
    commands: EngineCommands,
    log: Arc<Log>,
    midi_clock: Slot<Matcher, Listener>,
    mtc: Slot<Matcher, Listener>,
}

impl Sources {
    fn update(&mut self, situation: &Situation) {
        let Situation {
            moment,
            transport,
            inputs,
        } = situation;
        let device = match &transport.midi_clock_device {
            Some(name) => inputs::matcher(inputs, name),
            None => Matcher::Any,
        };
        let clock = (moment.tempo_source == TempoSource::MidiClock).then_some(device);
        let (commands, log) = (&self.commands, &self.log);
        self.midi_clock
            .update(clock, |device| follow_midi_clock(device, commands, log));
        let device = match &inputs.timecode.mtc {
            Some(name) => inputs::matcher(inputs, name),
            None => Matcher::Any,
        };
        let mtc = (moment.transport.source == ClockSource::Mtc).then_some(device);
        self.mtc
            .update(mtc, |device| follow_mtc(device, commands, log));
    }
}

/// Of several devices, the one that is listened to.
#[derive(Default)]
struct Chosen(Option<(u32, Instant)>);

impl Chosen {
    /// Whether to listen to a device that has just sent something. Also returns whether it is another
    /// one than before.
    fn choose(&mut self, device: u32, at: Instant) -> Option<bool> {
        match self.0 {
            Some((other, last))
                if other != device && at.saturating_duration_since(last) < SILENCE =>
            {
                None
            }
            before => {
                self.0 = Some((device, at));
                Some(before.is_none_or(|(other, _)| other != device))
            }
        }
    }
}

fn follow_midi_clock(
    device: &Matcher,
    commands: &EngineCommands,
    log: &Arc<Log>,
) -> Option<Listener> {
    let commands = commands.clone();
    let start = Instant::now();
    let state = Mutex::new((Chosen::default(), MidiClock::default()));
    let on_message = move |device, at: Instant, message: &[u8]| {
        if !matches!(message[0], 0xF2 | 0xF8..=0xFC) {
            return;
        }
        let (chosen, clock) = &mut *state.lock().unwrap();
        let Some(new) = chosen.choose(device, at) else {
            return;
        };
        if new {
            *clock = MidiClock::default();
        }
        let time = at.saturating_duration_since(start).as_secs_f64();
        if let Some(ClockTempo { time, bpm, beat }) = clock.receive(time, message) {
            let sample = TempoSample {
                source: TempoSource::MidiClock,
                bpm,
                beat,
            };
            let at = start + Duration::from_secs_f64(time.max(0.0));
            commands.tempo(at, sample);
        }
    };
    listen(device, "MIDI clock", log, on_message)
}

fn follow_mtc(device: &Matcher, commands: &EngineCommands, log: &Arc<Log>) -> Option<Listener> {
    let commands = commands.clone();
    let state = Mutex::new((Chosen::default(), MidiTimecode::default()));
    let on_message = move |device, at: Instant, message: &[u8]| {
        if !matches!(message[0], 0xF1 | 0xF0) {
            return;
        }
        let (chosen, timecode) = &mut *state.lock().unwrap();
        let Some(new) = chosen.choose(device, at) else {
            return;
        };
        if new {
            *timecode = MidiTimecode::default();
        }
        if let Some(sample) = timecode.receive(message).and_then(mtc_sample) {
            commands.clock(at, sample);
        }
    };
    listen(device, "MTC", log, on_message)
}

/// Nothing if it makes no sense.
fn mtc_sample(found: TimecodeFound) -> Option<ClockSample> {
    let TimecodeFound {
        time,
        quarters,
        running,
    } = found;
    let rate = match time.rate {
        0 => TimecodeRate::F24,
        1 => TimecodeRate::F25,
        2 => TimecodeRate::F2997Drop,
        _ => TimecodeRate::F30,
    };
    let TimecodeParts {
        hours,
        minutes,
        seconds,
        frames,
        ..
    } = time;
    let timecode = Timecode::new(rate, hours, minutes, seconds, frames)?;
    let frame = 1.0 / rate.fps();
    Some(ClockSample {
        source: ClockSource::Mtc,
        position: timecode.position() + f64::from(quarters) * frame / 4.0,
        running,
        interval: frame / 4.0,
        frame,
    })
}

fn listen(
    device: &Matcher,
    what: &'static str,
    log: &Arc<Log>,
    on_message: impl Fn(u32, Instant, &[u8]) + Send + std::marker::Sync + 'static,
) -> Option<Listener> {
    let problem = {
        let log = log.clone();
        move |message: String| {
            let message = format!("{what} cannot be received: {message}");
            log.write(LogLevel::Error, message);
        }
    };
    let on_error = problem.clone();
    Listener::start(device.clone(), on_message, on_error)
        .map_err(|error| problem(error.to_string()))
        .ok()
}
