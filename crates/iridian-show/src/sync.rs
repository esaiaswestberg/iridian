//! What the tempo and the transport can follow.

use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use iridian_audio::{
    input::{Block, Input, InputConfig},
    ltc::LtcDecoder,
    player::{Conductor, Heard, Player, PlayerConfig, Target, TrackConfig},
};
use iridian_core::{
    playback::{DEFAULT_BPM, Moment},
    timecode::{Timecode, TimecodeRate},
    transport::{
        AudioSample, ClockSample, ClockSource, TempoSample, TempoSource, Tracks, TransportConfig,
    },
};
use iridian_engine::EngineCommands;
use iridian_io_dmx::artnet::{self, ArtNet, ArtTimecode, TimecodeListener};
use iridian_io_input::{
    link::Link,
    midi::{ClockTempo, Listener, Matcher, MidiClock, MidiTimecode, TimecodeFound, TimecodeParts},
};
use iridian_project::{ArtNetTimecodeConfig, AudioInputConfig, InputsConfig};
use iridian_script::LogLevel;

use crate::{Log, hearing::Hearing, inputs};

/// How often to find out what is followed.
const INTERVAL: Duration = Duration::from_millis(50);

/// A source that says nothing for this long may be replaced by another.
const SILENCE: Duration = Duration::from_secs(1);

/// What decides which sources are needed.
pub struct Situation {
    pub moment: Arc<Moment>,
    /// What the code says.
    pub transport: TransportConfig,
    pub tracks: Tracks,
    pub project: PathBuf,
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
        network: impl Fn() -> io::Result<Arc<ArtNet>> + Send + 'static,
        hearing: Arc<Hearing>,
        now: impl Fn() -> Option<(Instant, Arc<Moment>)> + Send + std::marker::Sync + 'static,
        situation: impl Fn() -> Option<Situation> + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let mut sources = Sources {
            commands,
            log,
            midi_clock: Slot::default(),
            link: Slot::default(),
            quantum: Arc::default(),
            mtc: Slot::default(),
            artnet: Slot::default(),
            ltc: Slot::default(),
            player: Slot::default(),
            audio: Slot::default(),
            hearing,
            now: Arc::new(now),
            network: Box::new(network),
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

/// When the engine's clock was 0, and how the engine is doing. Nothing once the project is closed.
type Now = Arc<dyn Fn() -> Option<(Instant, Arc<Moment>)> + Send + std::marker::Sync>;

struct Sources {
    commands: EngineCommands,
    log: Arc<Log>,
    midi_clock: Slot<Matcher, Listener>,
    link: Slot<(), Link>,
    /// Kept apart, so that Link does not start again when it changes.
    quantum: Arc<Mutex<f64>>,
    mtc: Slot<Matcher, Listener>,
    artnet: Slot<ArtNetTimecodeConfig, TimecodeListener>,
    ltc: Slot<InputConfig, Input>,
    player: Slot<PlayerConfig, Player>,
    /// What code and the tempo react to, unless it is the player.
    audio: Slot<InputConfig, Input>,
    hearing: Arc<Hearing>,
    now: Now,
    /// Gets the app's connection to Art-Net.
    network: Box<dyn Fn() -> io::Result<Arc<ArtNet>> + Send>,
}

impl Sources {
    fn update(&mut self, situation: &Situation) {
        let Situation {
            moment,
            transport,
            inputs,
            tracks,
            project,
        } = situation;
        let device = match &transport.midi_clock_device {
            Some(name) => inputs::matcher(inputs, name),
            None => Matcher::Any,
        };
        let clock = (moment.tempo_source == TempoSource::MidiClock).then_some(device);
        let (commands, log) = (&self.commands, &self.log);
        self.midi_clock
            .update(clock, |device| follow_midi_clock(device, commands, log));
        let bar = f64::from(transport.beats_per_bar);
        *self.quantum.lock().unwrap() = transport.link_quantum.unwrap_or(bar);
        let link = (moment.tempo_source == TempoSource::Link).then_some(());
        if link.is_none() && self.link.config.is_some() {
            commands.link_peers(0);
        }
        let (quantum, now) = (&self.quantum, &self.now);
        self.link
            .update(link, |()| follow_link(quantum, commands, now, log));
        let device = match &inputs.timecode.mtc {
            Some(name) => inputs::matcher(inputs, name),
            None => Matcher::Any,
        };
        let mtc = (moment.transport.source == ClockSource::Mtc).then_some(device);
        self.mtc
            .update(mtc, |device| follow_mtc(device, commands, log));
        let artnet = moment.transport.source == ClockSource::ArtnetTc;
        let artnet = artnet.then(|| inputs.timecode.artnet.clone());
        let network = &self.network;
        self.artnet.update(artnet, |config| {
            let listener = follow_artnet(config, commands, network);
            listener
                .map_err(|error| {
                    let message = format!("Art-Net timecode cannot be received: {error}");
                    log.write(LogLevel::Error, message);
                })
                .ok()
        });
        let ltc = moment.transport.source == ClockSource::Ltc;
        let ltc = ltc.then(|| audio_input(&inputs.timecode.ltc));
        self.ltc
            .update(ltc, |input| hear(input, "LTC", log, follow_ltc(commands)));
        let play = moment.transport.source == ClockSource::Audio && !tracks.tracks.is_empty();
        let play = play.then(|| PlayerConfig {
            device: tracks.output.clone(),
            tracks: tracks
                .tracks
                .iter()
                .map(|track| TrackConfig {
                    path: project.join(&track.file),
                    start: track.start,
                })
                .collect(),
        });
        let (now, hearing) = (&self.now, &self.hearing);
        let listen = moment.tempo_source == TempoSource::Audio || hearing.is_wanted();
        let audio = (listen && play.is_none()).then(|| audio_input(&inputs.audio));
        self.audio.update(audio, |input| {
            let hearing = hearing.clone();
            hear(input, "Audio", log, move |block| hearing.hear(block))
        });
        self.player.update(play, |config| {
            let conductor = ShowConductor {
                commands: commands.clone(),
                log: log.clone(),
                now: now.clone(),
                hearing: hearing.clone(),
            };
            Player::start(config.clone(), conductor)
                .map_err(|error| {
                    let message = format!("Audio cannot be played: {error}");
                    log.write(LogLevel::Error, message);
                })
                .ok()
        });
    }
}

/// Has audio played along with the transport, and the transport follow it.
struct ShowConductor {
    commands: EngineCommands,
    log: Arc<Log>,
    now: Now,
    hearing: Arc<Hearing>,
}

impl Conductor for ShowConductor {
    fn target(&self) -> Option<Target> {
        let (start, moment) = (self.now)()?;
        let transport = &moment.transport;
        Some(Target {
            playing: transport.playing && transport.source == ClockSource::Audio,
            position: transport.position,
            at: start + moment.time,
            epoch: transport.epoch,
            waiting: transport.waiting,
        })
    }

    fn heard(&self, heard: Heard) {
        let Heard {
            at,
            position,
            epoch,
        } = heard;
        self.commands.audio(at, AudioSample { epoch, position });
    }

    fn sound(&self, block: Block) {
        self.hearing.hear(block);
    }

    fn available(&self, available: bool) {
        self.commands.audio_available(available);
    }

    fn problem(&self, message: String) {
        self.log.write(LogLevel::Error, message);
    }
}

fn audio_input(config: &AudioInputConfig) -> InputConfig {
    InputConfig {
        device: config.device.clone(),
        channel: config.channel.unwrap_or(1),
    }
}

/// Of several sources, the one that is listened to.
struct Chosen<T>(Option<(T, Instant)>);

impl<T> Default for Chosen<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Copy + PartialEq> Chosen<T> {
    /// Whether to listen to a device that has just sent something. Also returns whether it is another
    /// one than before.
    fn choose(&mut self, device: T, at: Instant) -> Option<bool> {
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

fn follow_link(
    quantum: &Arc<Mutex<f64>>,
    commands: &EngineCommands,
    now: &Now,
    log: &Arc<Log>,
) -> Option<Link> {
    let (quantum, now, commands) = (quantum.clone(), now.clone(), commands.clone());
    let quantum = move || *quantum.lock().unwrap();
    let bpm = move || now().map_or(DEFAULT_BPM, |(_, moment)| moment.bpm);
    let last = Mutex::new(0);
    let link = Link::start(quantum, bpm, move |state| {
        let mut last = last.lock().unwrap();
        if std::mem::replace(&mut *last, state.peers) != state.peers {
            commands.link_peers(state.peers);
        }
        if state.peers > 0 {
            let sample = TempoSample {
                source: TempoSource::Link,
                bpm: state.bpm,
                beat: Some(state.beat),
            };
            commands.tempo(state.at, sample);
        }
    });
    link.map_err(|error| {
        let message = format!("Ableton Link cannot be used: {error}");
        log.write(LogLevel::Error, message);
    })
    .ok()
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
    let rate = rate(time.rate);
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

/// How fast timecode is, in the order that MIDI and Art-Net have.
fn rate(number: u8) -> TimecodeRate {
    match number {
        0 => TimecodeRate::F24,
        1 => TimecodeRate::F25,
        2 => TimecodeRate::F2997Drop,
        _ => TimecodeRate::F30,
    }
}

fn follow_artnet(
    config: &ArtNetTimecodeConfig,
    commands: &EngineCommands,
    network: impl Fn() -> io::Result<Arc<ArtNet>>,
) -> io::Result<TimecodeListener> {
    let network = match config.port.unwrap_or(artnet::PORT) {
        artnet::PORT => network()?,
        port => {
            let host = config.host.unwrap_or(Ipv4Addr::UNSPECIFIED);
            ArtNet::open_at(SocketAddrV4::new(host, port))?
        }
    };
    let commands = commands.clone();
    let from = config.from;
    let mut chosen = Chosen::default();
    let mut repeats = Repeats::default();
    Ok(network.listen(move |sender, at, timecode| {
        if from.is_some_and(|from| from != sender) {
            return;
        }
        let Some(new) = chosen.choose((sender, timecode.stream), at) else {
            return;
        };
        if new {
            repeats = Repeats::default();
        }
        if let Some(sample) = repeats.receive(at, timecode) {
            commands.clock(at, sample);
        }
    }))
}

/// Timecode that is sent again and again has stopped, but the same one can also be sent a few times while
/// it runs.
#[derive(Default)]
struct Repeats {
    /// The last one, when it first came, and whether it has stopped there.
    last: Option<(ArtTimecode, Instant, bool)>,
}

/// How long timecode has to stay the same to have stopped, in frames.
const STOPPED: f64 = 4.0;

impl Repeats {
    /// What it says. Nothing if that is not new, or makes no sense.
    fn receive(&mut self, at: Instant, timecode: ArtTimecode) -> Option<ClockSample> {
        let rate = rate(timecode.rate);
        let frame = 1.0 / rate.fps();
        let ArtTimecode {
            hours,
            minutes,
            seconds,
            frames,
            ..
        } = timecode;
        let position = Timecode::new(rate, hours, minutes, seconds, frames)?.position();
        let running = match &mut self.last {
            Some((last, since, stopped)) if *last == timecode => {
                let same_for = at.saturating_duration_since(*since).as_secs_f64();
                if same_for < STOPPED * frame || std::mem::replace(stopped, true) {
                    return None;
                }
                false
            }
            _ => {
                self.last = Some((timecode, at, false));
                true
            }
        };
        Some(ClockSample {
            source: ClockSource::ArtnetTc,
            position,
            running,
            interval: frame,
            frame,
        })
    }
}

fn follow_ltc(commands: &EngineCommands) -> impl FnMut(Block) + use<> {
    let commands = commands.clone();
    let mut decoder: Option<(f64, LtcDecoder)> = None;
    move |block| {
        // It changes if another device is used.
        if decoder.as_ref().is_none_or(|(rate, _)| *rate != block.rate) {
            decoder = Some((block.rate, LtcDecoder::new(block.rate)));
        }
        let Some((_, decoder)) = &mut decoder else {
            return;
        };
        decoder.push(block.samples, |timecode, end| {
            let at = block.at + Duration::from_secs_f64(end as f64 / block.rate);
            let frame = 1.0 / timecode.rate.fps();
            commands.clock(
                at,
                ClockSample {
                    source: ClockSource::Ltc,
                    // The next one starts now.
                    position: timecode.position() + frame,
                    running: true,
                    interval: frame,
                    frame,
                },
            );
        });
    }
}

/// Listens to an audio input.
fn hear(
    input: &InputConfig,
    what: &'static str,
    log: &Arc<Log>,
    on_block: impl FnMut(Block) + Send + 'static,
) -> Option<Input> {
    let problem = {
        let log = log.clone();
        move |message: String| {
            let message = format!("{what} cannot be received: {message}");
            log.write(LogLevel::Error, message);
        }
    };
    let on_error = problem.clone();
    Input::start(input.clone(), on_block, on_error)
        .map_err(|error| problem(error.to_string()))
        .ok()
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
