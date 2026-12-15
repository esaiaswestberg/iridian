//! Runs a project without real time or outputs, and records what it would send.

use std::{
    fmt,
    io::{self, Read, Write},
    path::Path,
    sync::{Arc, mpsc},
    time::Duration,
};

use iridian_core::{
    Frame, Problem, ShowGraph, UNIVERSE_SIZE, UniverseFrame, UniverseId,
    playback::{Applied, Moment, PlaybackCommand},
    show::Command,
    transport::{ClockSource, TempoSource, TimeInput},
};
use iridian_engine::{Clock, FakeClock, FrameRate, OverlayValue, Pacer, Renderer, Sent, Tick};
use iridian_project::Manifest;
use iridian_script::{
    FRAME_BUDGET, FRAME_LIMIT, FrameUpdate, KeptValues, LOAD_LIMIT, LogEntry, LogLevel, Script,
    ScriptError, ScriptOptions, Ticker, TranspileCache,
};

use crate::frames::Places;

const MAGIC: &[u8; 8] = b"IRIDREC1";

/// Every frame of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub frame_rate: f64,
    pub frames: Vec<Frame>,
}

/// Runs a project from 0 up to and including `until`, as fast as possible. The result only depends
/// on the project.
pub fn record(
    project: &Path,
    until: Duration,
    log: impl Fn(LogEntry) + Send + Sync + 'static,
) -> Result<Recording, Vec<Problem>> {
    let mut offline = Offline::start(project, Arc::new(|_, _| None), log)?;
    let mut frames = Vec::new();
    while let Some(frame) = offline.frame_until(until)? {
        frames.push(frame);
    }
    Ok(Recording {
        frame_rate: offline.rate.hz(),
        frames,
    })
}

/// A project that runs without real time or outputs, a frame at a time, as fast as it can. Its
/// script runs in step with it.
pub struct Offline {
    show: Arc<ShowGraph>,
    places: Places,
    _script: Script,
    ticker: Ticker,
    updates: mpsc::Receiver<Result<FrameUpdate, ScriptError>>,
    clock: FakeClock,
    pacer: Pacer,
    rate: FrameRate,
    renderer: Renderer,
    overlay: Vec<OverlayValue>,
    number: u64,
    time: Duration,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
}

/// One problem, for what has no location.
fn problem(message: String) -> Vec<Problem> {
    vec![Problem {
        message,
        location: None,
    }]
}

fn script_problem(error: ScriptError) -> Vec<Problem> {
    vec![Problem {
        message: error.message,
        location: error.location,
    }]
}

impl Offline {
    /// Loads the code, and does what it says to do when it is loaded. Controls start with the values
    /// that `kept` gives, as they do when the code is loaded again in the app.
    pub fn start(
        project: &Path,
        kept: Arc<KeptValues>,
        log: impl Fn(LogEntry) + Send + Sync + 'static,
    ) -> Result<Self, Vec<Problem>> {
        let manifest = Manifest::load(project).map_err(|e| problem(e.to_string()))?;
        let rate = FrameRate::new(manifest.frame_rate).map_err(|e| problem(e.to_string()))?;

        let log: Arc<dyn Fn(LogEntry) + Send + Sync> = Arc::new(log);
        let (tx, rx) = mpsc::channel();
        let options = ScriptOptions {
            project: project.into(),
            entry: manifest.entry,
            cache: TranspileCache::default(),
            code: None,
            load_limit: LOAD_LIMIT,
            frame_limit: FRAME_LIMIT,
            frame_budget: FRAME_BUDGET,
            now: Arc::new(Moment::default),
            kept,
            midi: Arc::new(|_| Default::default()),
            osc: Arc::new(|_| None),
            audio: Arc::new(Arc::default),
            log: log.clone(),
        };
        let script = Script::start(options, move |result| drop(tx.send(result)))
            .map_err(|e| problem(format!("Could not start the script: {e}")))?;
        let loaded = rx
            .recv()
            .map_err(|_| problem("The script ended unexpectedly".into()))?
            .map_err(script_problem)?;
        let show = Arc::new(ShowGraph::build(&loaded.declarations)?);
        let places = Places::new(show.clone(), &loaded.targets);
        let (tx, updates) = mpsc::channel();
        let stopped = tx.clone();
        let ticker = script.run(
            move |update| drop(tx.send(Ok(update))),
            move |error| drop(stopped.send(Err(error))),
        );

        let clock = FakeClock::new();
        let pacer = Pacer::new(rate, clock.now());
        let mut renderer = Renderer::new();
        execute(
            &mut renderer,
            &show,
            &loaded.declarations.commands,
            Duration::ZERO,
        );
        Ok(Self {
            show,
            places,
            _script: script,
            ticker,
            updates,
            clock,
            pacer,
            rate,
            renderer,
            overlay: Vec::new(),
            number: 0,
            time: Duration::ZERO,
            log,
        })
    }

    pub fn show(&self) -> &Arc<ShowGraph> {
        &self.show
    }

    /// Frames per second.
    pub fn rate(&self) -> f64 {
        self.rate.hz()
    }

    /// Does something as of now, as someone would in the app.
    pub fn execute(&mut self, command: &PlaybackCommand) {
        self.renderer.execute(&self.show, command, None, self.time);
    }

    /// Renders the next frame, unless it would be after `until`.
    fn frame_until(&mut self, until: Duration) -> Result<Option<Frame>, Vec<Problem>> {
        let (time, _) = self.pacer.wait(&self.clock);
        if time > until {
            return Ok(None);
        }
        self.time = time;
        // The values for the first frame are from when it was loaded.
        if self.number > 0 {
            self.ticker.tick(self.renderer.moment(&self.show, time));
            let update = self
                .updates
                .recv()
                .map_err(|_| problem("The script ended unexpectedly".into()))?
                .map_err(script_problem)?;
            let log = self.log.clone();
            self.overlay = self.places.overlay(&update, |message| {
                log(LogEntry {
                    level: LogLevel::Error,
                    message,
                    location: None,
                });
            });
            execute(&mut self.renderer, &self.show, &update.commands, time);
        }
        let tick = Tick {
            number: self.number,
            time,
            next: time,
        };
        self.number += 1;
        Ok(Some(self.renderer.render(&self.show, &self.overlay, tick)))
    }

    /// Renders the next frame.
    pub fn frame(&mut self) -> Result<Frame, Vec<Problem>> {
        Ok(self.frame_until(Duration::MAX)?.expect("there is no end"))
    }

    /// Goes to a time of the transport, in seconds, and plays from there, as someone would in the
    /// app: what happened before it is chased. The transport follows its own clock, as there is no
    /// timecode or audio here. With a tempo, that is the tempo, whatever the show's source of it.
    pub fn play_from(&mut self, position: f64, bpm: Option<f64>) -> Result<(), Vec<Problem>> {
        if self.number == 0 {
            self.frame()?;
        }
        let mut commands = vec![
            PlaybackCommand::TransportSource {
                source: ClockSource::Internal,
            },
            PlaybackCommand::TransportSeek {
                to: TimeInput::Seconds(position),
                initial: false,
            },
            PlaybackCommand::TransportPlay { initial: false },
        ];
        if let Some(bpm) = bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0) {
            // MIDI clock, Link and audio say nothing here.
            let source = TempoSource::Manual;
            commands.splice(
                0..0,
                [
                    PlaybackCommand::TempoSource { source },
                    PlaybackCommand::Bpm { bpm },
                ],
            );
        }
        for command in &commands {
            self.execute(command);
        }
        Ok(())
    }

    /// Plays until the transport is at a time, in seconds, or at most a frame after it, and returns
    /// that frame.
    pub fn play_until(&mut self, position: f64) -> Result<Frame, Vec<Problem>> {
        // Ten minutes of frames, in case the transport does not move.
        let most = (600.0 * self.rate.hz()) as u64;
        for _ in 0..most {
            let frame = self.frame()?;
            // Not a bit before, as what happens then would not have happened yet.
            if self.moment().transport.position >= position {
                return Ok(frame);
            }
        }
        Err(problem(format!(
            "The transport did not get to {position} seconds"
        )))
    }

    /// What the last frame set each attribute to, after merging, before channels.
    pub fn sent(&mut self) -> Sent {
        let mut sent = Sent::default();
        self.renderer.take_sent(&mut sent);
        sent
    }

    /// What runs, where cue stacks are, and the transport, as of the last frame.
    pub fn moment(&self) -> Moment {
        self.renderer.moment(&self.show, self.time)
    }
}

fn execute(renderer: &mut Renderer, show: &ShowGraph, commands: &[Command], time: Duration) {
    for command in commands {
        match command {
            Command::Blackout { on } => renderer.set_blackout(*on),
            Command::Playback { seq, command } => {
                let from = Applied {
                    generation: 0,
                    seq: *seq,
                };
                renderer.execute(show, command, Some(from), time);
            }
            // There is nobody to receive it.
            Command::Midi { .. } | Command::Osc { .. } => {}
        }
    }
}

impl Recording {
    /// Writes the binary format that is described in docs/architecture/engine.md.
    pub fn write(&self, mut to: impl Write) -> io::Result<()> {
        to.write_all(MAGIC)?;
        to.write_all(&self.frame_rate.to_le_bytes())?;
        for frame in &self.frames {
            to.write_all(&frame.number.to_le_bytes())?;
            to.write_all(&(frame.time.as_nanos() as u64).to_le_bytes())?;
            let changed = changed(frame);
            to.write_all(&(changed.len() as u32).to_le_bytes())?;
            for universe in changed {
                to.write_all(&universe.id.get().to_le_bytes())?;
                to.write_all(&*universe.slots)?;
            }
        }
        to.flush()
    }

    pub fn read(mut from: impl Read) -> io::Result<Self> {
        let invalid = |message: &str| io::Error::new(io::ErrorKind::InvalidData, message);
        if &bytes::<8>(&mut from)? != MAGIC {
            return Err(invalid("not a recording"));
        }
        let frame_rate = f64::from_le_bytes(bytes(&mut from)?);
        let mut frames: Vec<Frame> = Vec::new();
        loop {
            let number = match bytes(&mut from) {
                Ok(number) => u64::from_le_bytes(number),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            };
            let time = Duration::from_nanos(u64::from_le_bytes(bytes(&mut from)?));
            let mut universes = frames.last().map_or(vec![], |f| f.universes.clone());
            for _ in 0..u32::from_le_bytes(bytes(&mut from)?) {
                let id = UniverseId::new(u32::from_le_bytes(bytes(&mut from)?))
                    .map_err(|_| invalid("universe 0"))?;
                let universe = UniverseFrame {
                    id,
                    slots: Arc::new(bytes::<UNIVERSE_SIZE>(&mut from)?),
                    changed_in: number,
                };
                match universes.binary_search_by_key(&id, |u| u.id) {
                    Ok(i) => universes[i] = universe,
                    Err(i) => universes.insert(i, universe),
                }
            }
            frames.push(Frame {
                number,
                time,
                universes,
            });
        }
        Ok(Self { frame_rate, frames })
    }
}

fn bytes<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn changed(frame: &Frame) -> Vec<&UniverseFrame> {
    let universes = frame.universes.iter();
    universes.filter(|u| u.changed_in == frame.number).collect()
}

/// Lists what changes and when, for comparing with a snapshot.
impl fmt::Display for Recording {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "{} frames at {} Hz", self.frames.len(), self.frame_rate)?;
        for frame in &self.frames {
            for universe in changed(frame) {
                let time = frame.time.as_secs_f64();
                write!(f, "{time:.3} s, universe {}:", universe.id)?;
                let slots = universe.slots.iter().enumerate();
                let mut lit = slots.filter(|(_, value)| **value > 0).peekable();
                if lit.peek().is_none() {
                    write!(f, " all zero")?;
                }
                for (i, value) in lit {
                    write!(f, " {}={value}", i + 1)?;
                }
                writeln!(f)?;
            }
        }
        Ok(())
    }
}
