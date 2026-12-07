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
    playback::{Applied, Moment},
    show::Command,
};
use iridian_engine::{Clock, FakeClock, FrameRate, Pacer, Renderer, Tick};
use iridian_project::Manifest;
use iridian_script::{
    FRAME_BUDGET, FRAME_LIMIT, LOAD_LIMIT, LogEntry, LogLevel, Script, ScriptOptions,
    TranspileCache,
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
    let problem = |message: String| {
        vec![Problem {
            message,
            location: None,
        }]
    };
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
        kept: Arc::new(|_, _| None),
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
        .map_err(|e| {
            vec![Problem {
                message: e.message,
                location: e.location,
            }]
        })?;
    let show = Arc::new(ShowGraph::build(&loaded.declarations)?);
    let mut places = Places::new(show.clone(), &loaded.targets);
    let (tx, updates) = mpsc::channel();
    let stopped = tx.clone();
    let ticker = script.run(
        move |update| drop(tx.send(Ok(update))),
        move |error| drop(stopped.send(Err(error))),
    );

    let clock = FakeClock::new();
    let mut pacer = Pacer::new(rate, clock.now());
    let mut renderer = Renderer::new();
    execute(
        &mut renderer,
        &show,
        &loaded.declarations.commands,
        Duration::ZERO,
    );
    let mut overlay = Vec::new();
    let mut frames = Vec::new();
    for number in 0.. {
        let (time, _) = pacer.wait(&clock);
        if time > until {
            break;
        }
        // The values for the first frame are from when it was loaded.
        if number > 0 {
            ticker.tick(renderer.moment(&show, time));
            let update = updates
                .recv()
                .map_err(|_| problem("The script ended unexpectedly".into()))?
                .map_err(|e| {
                    vec![Problem {
                        message: e.message,
                        location: e.location,
                    }]
                })?;
            overlay = places.overlay(&update, |message| {
                log(LogEntry {
                    level: LogLevel::Error,
                    message,
                    location: None,
                });
            });
            execute(&mut renderer, &show, &update.commands, time);
        }
        let tick = Tick {
            number,
            time,
            next: time,
        };
        frames.push(renderer.render(&show, &overlay, tick));
    }
    Ok(Recording {
        frame_rate: rate.hz(),
        frames,
    })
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
