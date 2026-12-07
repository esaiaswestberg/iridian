//! Audio files.

use std::{fs::File, ops::Range, path::Path};

use symphonia::core::{
    codecs::audio::{AudioDecoder, AudioDecoderOptions},
    errors::Error,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
    units::Timestamp,
};

/// Left and right.
pub type Stereo = [f32; 2];

/// Compressed files only sound right a few packets after a point that was gone to.
const LEAD: u64 = 4608;

/// How far ahead it is quicker to read on than to go there, in samples.
const NEAR: u64 = 96_000;

/// Reads a file from anywhere, a bit at a time.
pub struct AudioFile {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    rate: f64,
    /// Nothing until it is known.
    length: Option<u64>,
    /// What has been read last, and which sample it starts with.
    buffer: Vec<Stereo>,
    start: u64,
    ended: bool,
}

impl AudioFile {
    pub fn open(path: &Path) -> Result<Self, String> {
        let text = |error: Error| match error {
            Error::Unsupported(_) => "it is not a WAV, AIFF, MP3 or FLAC file".to_owned(),
            error => error.to_string(),
        };
        let file = File::open(path).map_err(|error| error.to_string())?;
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let (options, metadata) = (FormatOptions::default(), MetadataOptions::default());
        let probe = symphonia::default::get_probe();
        let format = probe
            .probe(&hint, source, options, metadata)
            .map_err(text)?;
        let no_sound = "there is no sound in it";
        let track = format.default_track(TrackType::Audio).ok_or(no_sound)?;
        let params = track.codec_params.as_ref().and_then(|p| p.audio());
        let params = params.ok_or(no_sound)?;
        let rate = params.sample_rate.ok_or(no_sound)?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(text)?;
        Ok(Self {
            track: track.id,
            rate: rate.into(),
            length: track.num_frames,
            decoder,
            format,
            buffer: Vec::new(),
            start: 0,
            ended: false,
        })
    }

    /// Samples per second.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// In samples. Nothing until it is known.
    pub fn length(&self) -> Option<u64> {
        self.length
    }

    /// Some samples. There may be fewer, if it ends before.
    pub fn read(&mut self, range: Range<u64>) -> &[Stereo] {
        let end = self.start + self.buffer.len() as u64;
        if range.start < self.start || range.start > end + NEAR {
            self.seek(range.start);
        }
        while !self.ended && self.start + (self.buffer.len() as u64) < range.end {
            // What is not needed any more.
            let unneeded = range.start.saturating_sub(self.start) as usize;
            let unneeded = unneeded.min(self.buffer.len());
            self.buffer.drain(..unneeded);
            self.start += unneeded as u64;
            self.next();
        }
        let len = self.buffer.len();
        let at = |sample: u64| (sample.saturating_sub(self.start) as usize).min(len);
        &self.buffer[at(range.start)..at(range.end)]
    }

    fn seek(&mut self, sample: u64) {
        let ts = Timestamp::new(sample.saturating_sub(LEAD) as i64);
        let to = SeekTo::Timestamp {
            ts,
            track_id: self.track,
        };
        self.buffer.clear();
        match self.format.seek(SeekMode::Accurate, to) {
            Ok(to) => {
                self.start = to.actual_ts.get().max(0) as u64;
                self.ended = false;
            }
            Err(_) => {
                self.start = sample;
                self.ended = true;
            }
        }
        self.decoder.reset();
    }

    /// Reads a packet.
    fn next(&mut self) {
        let end = self.start + self.buffer.len() as u64;
        let packet = match self.format.next_packet() {
            Ok(Some(packet)) if packet.track_id == self.track => packet,
            Ok(Some(_)) => return,
            // It may be broken.
            Ok(None) | Err(_) => {
                self.ended = true;
                self.length = Some(end);
                return;
            }
        };
        let Ok(sound) = self.decoder.decode(&packet) else {
            return;
        };
        let channels = sound.spec().channels().count();
        let mut samples: Vec<f32> = Vec::new();
        sound.copy_to_vec_interleaved(&mut samples);
        let first = packet.pts.get() + packet.trim_start.get() as i64;
        let mut frames: Vec<Stereo> = match channels {
            0 => return,
            1 => samples.iter().map(|x| [*x; 2]).collect(),
            n => samples.chunks_exact(n).map(|x| [x[0], x[1]]).collect(),
        };
        let already = (end as i64 - first).clamp(0, frames.len() as i64);
        frames.drain(..already as usize);
        // Something is missing in a broken file.
        let missing = (first - end as i64).clamp(0, NEAR as i64);
        self.buffer
            .resize(self.buffer.len() + missing as usize, [0.0; 2]);
        self.buffer.append(&mut frames);
    }
}

/// How many samples on each side a sample at another rate is made of.
const TAPS: usize = 16;
const PHASES: usize = 256;

/// Plays a file at another rate than its own.
pub struct Resampled {
    file: AudioFile,
    /// Samples of the file per sample.
    ratio: f64,
    /// How much of each sample to use, for each distance to the one before. Empty if the rate is the same.
    weights: Vec<[f32; 2 * TAPS]>,
}

impl Resampled {
    pub fn new(file: AudioFile, rate: f64) -> Self {
        let ratio = file.rate / rate;
        // Higher frequencies than it can have would become others.
        let cutoff = (1.0 / ratio).min(1.0) * 0.95;
        let weights = match ratio == 1.0 {
            true => vec![],
            false => (0..=PHASES)
                .map(|phase| {
                    let offset = phase as f64 / PHASES as f64 + TAPS as f64 - 1.0;
                    let mut row = [0.0; 2 * TAPS];
                    for (i, weight) in row.iter_mut().enumerate() {
                        let x = i as f64 - offset;
                        let pi = std::f64::consts::PI;
                        let sinc = match x * cutoff * pi {
                            0.0 => 1.0,
                            y => y.sin() / y,
                        };
                        let window = (x / TAPS as f64 * pi / 2.0).cos().max(0.0).powi(2);
                        *weight = (sinc * window) as f32;
                    }
                    let sum: f32 = row.iter().sum();
                    row.map(|weight| weight / sum)
                })
                .collect(),
        };
        Self {
            file,
            ratio,
            weights,
        }
    }

    /// In samples at the rate that it is played at. Nothing until it is known.
    pub fn length(&self) -> Option<u64> {
        let length = self.file.length? as f64 / self.ratio;
        Some(length.ceil() as u64)
    }

    /// Adds what there is from a sample on.
    pub fn mix(&mut self, from: u64, out: &mut [Stereo]) {
        if self.weights.is_empty() {
            let samples = self.file.read(from..from + out.len() as u64);
            for (out, x) in out.iter_mut().zip(samples) {
                *out = [out[0] + x[0], out[1] + x[1]];
            }
            return;
        }
        let at = |i: usize| (from + i as u64) as f64 * self.ratio;
        let first = at(0) as i64 - TAPS as i64 + 1;
        let end = at(out.len()) as i64 + TAPS as i64 + 1;
        let before = (-first).max(0) as usize;
        let samples = self.file.read(first.max(0) as u64..end as u64);
        for (i, out) in out.iter_mut().enumerate() {
            let position = at(i);
            let start = (position as i64 - TAPS as i64 + 1 - first) as usize;
            let phase = position.fract() * PHASES as f64;
            let (row, part) = (phase as usize, phase.fract() as f32);
            let (a, b) = (&self.weights[row], &self.weights[row + 1]);
            for tap in 0..2 * TAPS {
                let sample = (start + tap)
                    .checked_sub(before)
                    .and_then(|i| samples.get(i));
                if let Some(sample) = sample {
                    let weight = a[tap] + (b[tap] - a[tap]) * part;
                    out[0] += sample[0] * weight;
                    out[1] += sample[1] * weight;
                }
            }
        }
    }
}
