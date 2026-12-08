//! Sound that comes in.

use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use cpal::{
    ErrorKind,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

/// How often to look for a device that is not there, and for a different default device.
const RETRY: Duration = Duration::from_secs(1);

/// Which sound to listen to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputConfig {
    /// The name of the device. If there is none, what macOS uses.
    pub device: Option<String>,
    /// Counts from 1.
    pub channel: usize,
}

/// Some sound.
#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    /// When it started.
    pub at: Instant,
    /// Samples per second.
    pub rate: f64,
    pub samples: &'a [f32],
}

/// Listens to a device until dropped. If the device is unplugged, it waits until it is back.
pub struct Input {
    stop: Sender<Event>,
    thread: Option<JoinHandle<()>>,
}

enum Event {
    Stop,
    /// The device does not work any more.
    Lost,
}

type OnBlock = Box<dyn FnMut(Block) + Send>;

impl Input {
    /// What there is to say about the device is said once, not every time that it is tried.
    pub fn start(
        config: InputConfig,
        on_block: impl FnMut(Block) + Send + 'static,
        on_problem: impl Fn(String) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (stop, events) = mpsc::channel();
        let lost = stop.clone();
        let simulated = SIMULATED.lock().unwrap().clone();
        let thread = std::thread::Builder::new()
            .name("audio-input".into())
            .spawn(move || {
                let mut on_block: OnBlock = Box::new(on_block);
                if let Some(sound) = simulated {
                    return sound.play(&config, &mut *on_block, || events.try_recv().is_err());
                }
                let on_block = Arc::new(Mutex::new(on_block));
                let mut last_problem = None;
                loop {
                    let stream = open(&config, &on_block, &lost);
                    let problem = stream.as_ref().err().cloned();
                    if let Some(problem) = problem.clone().filter(|_| problem != last_problem) {
                        on_problem(problem);
                    }
                    last_problem = problem;
                    let device = stream.as_ref().ok().map(|(id, _)| id);
                    loop {
                        match events.recv_timeout(RETRY) {
                            Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                            Ok(Event::Lost) => {}
                            Err(RecvTimeoutError::Timeout) => {
                                // The default may be another one now.
                                let same =
                                    || find(&config).and_then(|d| id(&d)).ok().as_ref() == device;
                                if device.is_some() && same() {
                                    continue;
                                }
                            }
                        }
                        break;
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.stop.send(Event::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn find(config: &InputConfig) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    let Some(name) = &config.device else {
        let device = host.default_input_device();
        return device.ok_or_else(|| "there is no audio input".into());
    };
    let mut devices = host.input_devices().map_err(|error| error.to_string())?;
    devices
        .find(|device| device.description().is_ok_and(|d| d.name() == name))
        .ok_or_else(|| format!("there is no audio input called {name:?}"))
}

fn id(device: &cpal::Device) -> Result<cpal::DeviceId, String> {
    device.id().map_err(|error| error.to_string())
}

fn open(
    config: &InputConfig,
    on_block: &Arc<Mutex<OnBlock>>,
    lost: &Sender<Event>,
) -> Result<(cpal::DeviceId, cpal::Stream), String> {
    let device = find(config)?;
    let text = |error: cpal::Error| error.to_string();
    let format = device.default_input_config().map_err(text)?;
    let channels = usize::from(format.channels());
    let channel = config.channel.max(1) - 1;
    if channel >= channels {
        return Err(format!(
            "there is no channel {}, as the audio input has only {channels}",
            channel + 1
        ));
    }
    let rate = f64::from(format.sample_rate());
    let on_block = on_block.clone();
    let mut one = Vec::with_capacity(1 << 16);
    let on_data = move |data: &[f32], info: &cpal::InputCallbackInfo| {
        let time = info.timestamp();
        let ago = time.callback.saturating_duration_since(time.capture);
        let now = Instant::now();
        one.clear();
        one.extend(data.iter().skip(channel).step_by(channels));
        (on_block.lock().unwrap())(Block {
            at: now.checked_sub(ago).unwrap_or(now),
            rate,
            samples: &one,
        });
    };
    let lost = lost.clone();
    let on_error = move |error: cpal::Error| match error.kind() {
        ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
        _ => {
            let _ = lost.send(Event::Lost);
        }
    };
    let stream = device
        .build_input_stream(format.config(), on_data, on_error, None)
        .map_err(text)?;
    stream.play().map_err(text)?;
    Ok((id(&device)?, stream))
}

/// Sound that is used instead of that of any device, for tests.
#[derive(Clone, Debug)]
pub struct Simulated {
    /// When it starts.
    pub start: Instant,
    pub rate: f64,
    /// It has one after the other, as with devices.
    pub channels: usize,
    pub samples: Arc<[f32]>,
}

static SIMULATED: Mutex<Option<Simulated>> = Mutex::new(None);

/// From now on, no device is listened to.
pub fn simulate(sound: Simulated) {
    *SIMULATED.lock().unwrap() = Some(sound);
}

/// As many samples as come at once.
const BLOCK: usize = 512;

impl Simulated {
    fn play(
        &self,
        config: &InputConfig,
        on_block: &mut dyn FnMut(Block),
        go_on: impl Fn() -> bool,
    ) {
        let channel = config.channel.max(1) - 1;
        let after =
            |samples: usize| self.start + Duration::from_secs_f64(samples as f64 / self.rate);
        let mut one = Vec::with_capacity(BLOCK);
        let opened = Instant::now();
        for i in 0.. {
            let end = after((i + 1) * BLOCK);
            // What comes late is not lost.
            if end < opened {
                continue;
            }
            std::thread::sleep(end.saturating_duration_since(Instant::now()));
            if !go_on() {
                return;
            }
            let samples = self.samples.chunks(BLOCK * self.channels).nth(i);
            one.clear();
            one.extend(
                samples
                    .unwrap_or_default()
                    .iter()
                    .skip(channel)
                    .step_by(self.channels),
            );
            one.resize(BLOCK, 0.0);
            on_block(Block {
                at: after(i * BLOCK),
                rate: self.rate,
                samples: &one,
            });
        }
    }
}
