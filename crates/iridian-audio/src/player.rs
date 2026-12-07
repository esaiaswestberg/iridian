//! Plays audio files.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use cpal::{
    ErrorKind,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::{
    file::{AudioFile, Resampled, Stereo},
    input::Block,
};

/// How often to see whether there is something to do.
const INTERVAL: Duration = Duration::from_millis(4);

/// How often to try a device that is not there.
const RETRY: Duration = Duration::from_secs(1);

/// How much is read ahead, in seconds.
const AHEAD: f64 = 1.0;

/// How much of it is needed to start.
const ENOUGH: f64 = 0.1;

/// How long it takes to join in with a transport that does not wait for it, in seconds.
const JOIN: f64 = 0.2;

/// How long before it is heard others are told, in seconds. Then they can be on time.
const NOTICE: f64 = 0.04;

/// How many samples at once are read.
const BLOCK: usize = 1024;

/// How many samples it takes to stop, as it would click otherwise.
const FADE: usize = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerConfig {
    pub tracks: Vec<TrackConfig>,
    /// The name of the device. If there is none, what macOS uses.
    pub device: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackConfig {
    pub path: PathBuf,
    /// When it starts, in seconds.
    pub start: f64,
}

/// What to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub playing: bool,
    /// Where that is at a time, in seconds.
    pub position: f64,
    pub at: Instant,
    /// Changes when it starts, stops or goes somewhere else.
    pub epoch: u64,
    /// Whether it stays there until it is heard.
    pub waiting: bool,
}

/// What is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub at: Instant,
    /// In seconds.
    pub position: f64,
    pub epoch: u64,
}

/// What others have to do with a player.
pub trait Conductor: Send + 'static {
    /// What to play. Nothing to end.
    fn target(&self) -> Option<Target>;

    /// Something is heard, or is about to be.
    fn heard(&self, heard: Heard);

    /// This is what is heard, as of now.
    fn sound(&self, block: Block);

    /// Whether there is a device to play with.
    fn available(&self, available: bool);

    fn problem(&self, message: String);
}

/// Plays until dropped. If the device is unplugged, it waits until it is back.
pub struct Player {
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(config: PlayerConfig, conductor: impl Conductor) -> std::io::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("audio-player".into())
            .spawn(move || {
                let wait = || stopped.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout);
                run(&config, &conductor, wait);
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(config: &PlayerConfig, conductor: &impl Conductor, wait: impl Fn() -> bool) {
    for TrackConfig { path, .. } in &config.tracks {
        if let Err(problem) = AudioFile::open(path) {
            conductor.problem(format!("{} cannot be played: {problem}", path.display()));
        }
    }
    let mut output: Option<Output> = None;
    let mut last_problem = None;
    let mut last_try: Option<Instant> = None;
    while wait() {
        let Some(target) = conductor.target() else {
            return;
        };
        output = output.filter(|output| !output.lost.load(SeqCst));
        if output.is_none() && last_try.is_none_or(|last| last.elapsed() > RETRY) {
            last_try = Some(Instant::now());
            let opened = Output::open(config);
            conductor.available(opened.is_ok());
            let problem = opened.as_ref().err().cloned();
            if let Some(problem) = problem.clone().filter(|_| problem != last_problem) {
                conductor.problem(format!("Audio cannot be played: {problem}"));
            }
            last_problem = problem;
            output = opened.ok();
        }
        if let Some(output) = &mut output {
            output.follow(target);
            if let Some(heard) = output.heard() {
                conductor.heard(heard);
                output.tell(heard, |block| conductor.sound(block));
            }
        }
    }
}

/// A device that is open.
struct Output {
    lost: Arc<AtomicBool>,
    rate: f64,
    tracks: Vec<(u64, Resampled)>,
    sound: Producer<Stereo>,
    /// How many samples have been put in there.
    written: u64,
    orders: Producer<Order>,
    heard: Consumer<Heard>,
    /// What it is doing, if it plays.
    playing: Option<Playing>,
    /// Keeps it open.
    _device: Device,
}

struct Playing {
    epoch: u64,
    /// The next sample to read.
    next: u64,
    /// What has been read before that, but is not heard yet.
    ahead: VecDeque<f32>,
    /// Not given yet, as there is too little to start with.
    order: Option<Start>,
}

enum Device {
    Real { _stream: cpal::Stream },
    Simulated { _stop: Sender<()> },
}

/// What the device is to do.
#[derive(Clone, Copy, Debug)]
enum Order {
    /// Forgets all samples up to a number.
    Stop(u64),
    Start(Start),
}

#[derive(Clone, Copy, Debug)]
struct Start {
    /// The number of the first sample, and where it is on the timeline, in samples.
    number: u64,
    position: u64,
    epoch: u64,
    /// When which position has to be heard, in seconds, if that matters.
    align: Option<(Instant, f64)>,
}

impl Output {
    fn open(config: &PlayerConfig) -> Result<Self, String> {
        let simulated = SIMULATED.lock().unwrap().clone();
        let found = match &simulated {
            Some(_) => None,
            None => Some(find(config)?),
        };
        let format = found.as_ref().map(|(_, format)| *format);
        let rate = format.map_or(SIMULATED_RATE, |format| format.sample_rate());
        let rate = f64::from(rate);
        let (sound, sound_out) = RingBuffer::new((rate * AHEAD) as usize);
        let (orders, orders_out) = RingBuffer::new(64);
        let (heard_in, heard) = RingBuffer::new(1024);
        let callback = Callback {
            rate,
            sound: sound_out,
            orders: orders_out,
            heard: heard_in,
            read: 0,
            forget: 0,
            state: State::Silent,
        };
        let lost = Arc::new(AtomicBool::new(false));
        let device = match found {
            Some((device, format)) => open_real(&device, format, callback, lost.clone())?,
            None => simulated
                .map(|simulated| simulated.open(callback, lost.clone()))
                .transpose()?
                .ok_or("there is no audio output")?,
        };
        let tracks = config.tracks.iter().filter_map(|track| {
            let file = AudioFile::open(&track.path).ok()?;
            let start = (track.start * rate).round() as u64;
            Some((start, Resampled::new(file, rate)))
        });
        Ok(Self {
            lost,
            rate,
            tracks: tracks.collect(),
            sound,
            written: 0,
            orders,
            heard,
            playing: None,
            _device: device,
        })
    }

    fn order(&mut self, order: Order) {
        // If there is no space, the device does not work any more.
        if self.orders.push(order).is_err() {
            self.lost.store(true, SeqCst);
        }
    }

    fn follow(&mut self, target: Target) {
        let epoch = self.playing.as_ref().map(|playing| playing.epoch);
        if epoch != target.playing.then_some(target.epoch) {
            if self.playing.take().is_some() {
                self.order(Order::Stop(self.written));
            }
            if target.playing {
                self.begin(target);
            }
        }
        self.read_ahead();
    }

    fn begin(&mut self, target: Target) {
        let now = Instant::now();
        let position = match target.waiting {
            true => target.position,
            false => target.position + seconds_between(target.at, now) + JOIN,
        };
        let position = (position.max(0.0) * self.rate).round() as u64;
        self.playing = Some(Playing {
            epoch: target.epoch,
            next: position,
            ahead: VecDeque::new(),
            order: Some(Start {
                number: self.written,
                position,
                epoch: target.epoch,
                align: (!target.waiting).then_some((target.at, target.position)),
            }),
        });
    }

    fn read_ahead(&mut self) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        let enough = (ENOUGH * self.rate) as u64;
        let started = playing.next;
        // Not too much at once, as there may be something else to do.
        while self.sound.slots() >= BLOCK && playing.next - started < 2 * enough {
            let mut block = [[0.0; 2]; BLOCK];
            mix(&mut self.tracks, playing.next, &mut block);
            for sample in block {
                let _ = self.sound.push(sample);
                playing.ahead.push_back((sample[0] + sample[1]) / 2.0);
            }
            self.written += BLOCK as u64;
            playing.next += BLOCK as u64;
        }
        if let Some(start) = playing.order
            && self.written >= start.number + enough
        {
            playing.order = None;
            self.order(Order::Start(start));
        }
    }

    /// Says what has been heard by now.
    fn tell(&mut self, heard: Heard, say: impl FnOnce(Block)) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        let first = (playing.next - playing.ahead.len() as u64) as f64 / self.rate;
        // How long after that it is heard.
        let offset = first - heard.position;
        let since = seconds_between(heard.at, Instant::now()) - offset;
        let count = ((since * self.rate).max(0.0) as usize).min(playing.ahead.len());
        let samples: Vec<f32> = playing.ahead.drain(..count).collect();
        let distance = Duration::try_from_secs_f64(offset.abs()).unwrap_or_default();
        let at = match offset >= 0.0 {
            true => Some(heard.at + distance),
            false => heard.at.checked_sub(distance),
        };
        if let Some(at) = at.filter(|_| count > 0) {
            say(Block {
                at,
                rate: self.rate,
                samples: &samples,
            });
        }
    }

    /// The last that was heard.
    fn heard(&mut self) -> Option<Heard> {
        let mut last = None;
        while let Ok(heard) = self.heard.pop() {
            last = Some(heard);
        }
        let epoch = self.playing.as_ref().map(|playing| playing.epoch);
        last.filter(|heard| Some(heard.epoch) == epoch)
    }
}

/// Adds what all tracks have from a sample on.
fn mix(tracks: &mut [(u64, Resampled)], from: u64, out: &mut [Stereo]) {
    for (start, track) in tracks {
        let end = from + out.len() as u64;
        let over = track.length().is_some_and(|length| *start + length <= from);
        if over || *start >= end {
            continue;
        }
        // It may start in between.
        let skip = start.saturating_sub(from) as usize;
        track.mix(from.saturating_sub(*start), &mut out[skip..]);
    }
}

fn seconds_between(from: Instant, to: Instant) -> f64 {
    match to.checked_duration_since(from) {
        Some(since) => since.as_secs_f64(),
        None => -(from - to).as_secs_f64(),
    }
}

/// What the device calls when it needs something to play. It does not wait for anything.
struct Callback {
    rate: f64,
    sound: Consumer<Stereo>,
    orders: Consumer<Order>,
    heard: Producer<Heard>,
    /// How many samples have been taken from there, and how many of them are not for now.
    read: u64,
    forget: u64,
    state: State,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Silent,
    /// How many samples there are until it starts, and the next one's position.
    Playing {
        wait: u64,
        position: u64,
        epoch: u64,
    },
}

impl Callback {
    /// Fills in what is heard from a time on.
    fn fill(&mut self, out: &mut [Stereo], at: Instant) {
        out.fill([0.0; 2]);
        while let Ok(order) = self.orders.pop() {
            match order {
                Order::Stop(forget) => {
                    if let State::Playing { wait: 0, .. } = self.state {
                        self.fade(out);
                    }
                    self.state = State::Silent;
                    self.forget = forget;
                }
                Order::Start(start) => self.start(start, at),
            }
        }
        let forget = self.forget.saturating_sub(self.read) as usize;
        self.drop_samples(forget);
        let State::Playing {
            wait,
            position,
            epoch,
        } = &mut self.state
        else {
            return;
        };
        if self.forget > self.read {
            return;
        }
        let _ = self.heard.push(Heard {
            at: at + Duration::from_secs_f64(*wait as f64 / self.rate),
            position: *position as f64 / self.rate,
            epoch: *epoch,
        });
        let silent = (*wait).min(out.len() as u64);
        *wait -= silent;
        let out = &mut out[silent as usize..];
        // If there is too little, it carries on from there later.
        let mut taken = 0;
        while taken < out.len()
            && let Ok(sample) = self.sound.pop()
        {
            out[taken] = sample;
            taken += 1;
        }
        self.read += taken as u64;
        *position += taken as u64;
    }

    fn start(&mut self, start: Start, at: Instant) {
        let Start {
            number,
            position,
            epoch,
            align,
        } = start;
        // How many samples it is late.
        let late = match align {
            Some((when, right)) => {
                let right = right + seconds_between(when, at);
                (right * self.rate).round() as i64 - position as i64
            }
            None => -(NOTICE * self.rate) as i64,
        };
        let skip = late.max(0) as u64;
        self.forget = number + skip;
        self.state = State::Playing {
            wait: (-late).max(0) as u64,
            position: position + skip,
            epoch,
        };
    }

    fn fade(&mut self, out: &mut [Stereo]) {
        for (i, out) in out.iter_mut().take(FADE).enumerate() {
            let Ok(sample) = self.sound.pop() else { return };
            self.read += 1;
            let level = 1.0 - i as f32 / FADE as f32;
            *out = sample.map(|x| x * level);
        }
    }

    fn drop_samples(&mut self, count: usize) {
        let count = count.min(self.sound.slots());
        if let Ok(chunk) = self.sound.read_chunk(count) {
            chunk.commit_all();
            self.read += count as u64;
        }
    }
}

fn find(config: &PlayerConfig) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = cpal::default_host();
    let device = match &config.device {
        None => host
            .default_output_device()
            .ok_or("there is no audio output")?,
        Some(name) => {
            let mut devices = host.output_devices().map_err(|error| error.to_string())?;
            devices
                .find(|device| device.description().is_ok_and(|d| d.name() == name))
                .ok_or_else(|| format!("there is no audio output called {name:?}"))?
        }
    };
    let format = device.default_output_config();
    let format = format.map_err(|error| error.to_string())?;
    Ok((device, format))
}

fn open_real(
    device: &cpal::Device,
    format: cpal::SupportedStreamConfig,
    mut callback: Callback,
    lost: Arc<AtomicBool>,
) -> Result<Device, String> {
    let channels = usize::from(format.channels()).max(1);
    let mut buffer = vec![[0.0; 2]; 1 << 14];
    let on_data = move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
        let time = info.timestamp();
        let mut at = Instant::now() + time.playback.saturating_duration_since(time.callback);
        for data in data.chunks_mut(buffer.len() * channels) {
            let sound = &mut buffer[..data.len() / channels];
            callback.fill(sound, at);
            for (out, [left, right]) in data.chunks_exact_mut(channels).zip(&*sound) {
                match out {
                    [one] => *one = (left + right) / 2.0,
                    [l, r, rest @ ..] => {
                        (*l, *r) = (*left, *right);
                        rest.fill(0.0);
                    }
                    [] => {}
                }
            }
            at += Duration::from_secs_f64(sound.len() as f64 / callback.rate);
        }
    };
    let on_error = move |error: cpal::Error| match error.kind() {
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
        _ => lost.store(true, SeqCst),
    };
    let text = |error: cpal::Error| error.to_string();
    let stream = device
        .build_output_stream(format.config(), on_data, on_error, None)
        .map_err(text)?;
    stream.play().map_err(text)?;
    Ok(Device::Real { _stream: stream })
}

/// What was heard from a time on.
pub type Sound = (Instant, Vec<Stereo>);

/// A device that is used instead of real ones, for tests.
#[derive(Clone, Debug, Default)]
pub struct SimulatedOutput {
    /// At 48 kHz.
    pub heard: Arc<Mutex<Vec<Sound>>>,
    pub unplugged: Arc<AtomicBool>,
}

static SIMULATED: Mutex<Option<SimulatedOutput>> = Mutex::new(None);

/// From now on, nothing is played with real devices.
pub fn simulate() -> SimulatedOutput {
    let simulated = SimulatedOutput::default();
    *SIMULATED.lock().unwrap() = Some(simulated.clone());
    simulated
}

const SIMULATED_RATE: u32 = 48_000;
const SIMULATED_BLOCK: usize = 512;
/// How long it takes until something is heard.
const SIMULATED_LATENCY: Duration = Duration::from_millis(15);

impl SimulatedOutput {
    fn open(self, mut callback: Callback, lost: Arc<AtomicBool>) -> Result<Device, String> {
        if self.unplugged.load(SeqCst) {
            return Err("it is unplugged".into());
        }
        let (stop, stopped) = mpsc::channel();
        let length = Duration::from_secs_f64(SIMULATED_BLOCK as f64 / f64::from(SIMULATED_RATE));
        let work = move || {
            let mut next = Instant::now();
            loop {
                let wait = next.saturating_duration_since(Instant::now());
                if stopped.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
                if self.unplugged.load(SeqCst) {
                    return lost.store(true, SeqCst);
                }
                let mut block = vec![[0.0; 2]; SIMULATED_BLOCK];
                let at = next + SIMULATED_LATENCY;
                callback.fill(&mut block, at);
                self.heard.lock().unwrap().push((at, block));
                next += length;
            }
        };
        std::thread::Builder::new()
            .name("simulated-audio".into())
            .spawn(work)
            .map_err(|error| error.to_string())?;
        Ok(Device::Simulated { _stop: stop })
    }
}
