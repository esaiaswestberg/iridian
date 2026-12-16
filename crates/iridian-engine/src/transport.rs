//! Where the show is in time.

use std::collections::VecDeque;

use iridian_core::{
    ShowGraph,
    graph::GraphId,
    playback::{PlaybackCommand, SavedPlayback},
    transport::{
        AudioSample, ClockSample, ClockSignal, ClockSource, TimeInput, TimeMap, TransportConfig,
        TransportStatus,
    },
};

use crate::follower::{Follower, Outcome};

/// How far timecode can skip, in seconds, if what is in between is to happen anyway.
const SKIP: f64 = 0.5;

/// How far timecode can have gone until it is known that it is there, in seconds. What was to happen
/// since happens anyway.
const LATE: f64 = 0.2;

/// How long to wait for audio to be heard, in seconds.
const WAIT: f64 = 1.0;

/// How often audio says what is heard, and how long a frame of it is taken to be, in seconds.
const AUDIO: (f64, f64) = (0.01, 0.04);

/// Outlasts the code. All times are in seconds.
#[derive(Default)]
pub struct Transport {
    /// Which show this is for.
    show: Option<GraphId>,
    /// How many versions of the code there have been.
    versions: u64,
    /// What the code says, and what is used instead if that was changed since.
    declared: TransportConfig,
    config: TransportConfig,
    map: TimeMap,
    position: f64,
    playing: bool,
    /// When the position was last brought up to date.
    last: f64,
    follower: Follower,
    /// Changes when it starts, stops or goes somewhere else.
    epoch: u64,
    /// Whether audio can be played, and whether there is any.
    audio_available: bool,
    has_tracks: bool,
    /// Until when to wait for audio.
    waiting: Option<f64>,
    /// Whether timecode has gone somewhere else.
    located: bool,
    /// Where it has gone since, without playing what is in between.
    moved: Option<f64>,
    /// How it got to where it is.
    step: Step,
    /// The section that it plays over and over, as it was given, and in seconds.
    looped: Option<(TimeInput, TimeInput)>,
    range: Option<(f64, f64)>,
}

/// What has happened to the transport in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// Where it has started from.
    pub from: f64,
    pub to: f64,
    /// Whether it has gone to the start at once, without playing what is in between.
    pub jumped: bool,
    pub playing: bool,
}

impl Transport {
    /// Starts to use another version of the show, if it is one. The transport carries on.
    pub fn adopt(&mut self, show: &ShowGraph) {
        if self.show == Some(show.id) {
            return;
        }
        self.show = Some(show.id);
        self.versions += u64::from(show.from_code);
        self.map = show.time.clone();
        // Bars and markers may be somewhere else now.
        self.range = self
            .looped
            .as_ref()
            .and_then(|(from, to)| self.resolve(from, to));
        if self.range.is_none() {
            self.looped = None;
        }
        self.has_tracks = !show.tracks.tracks.is_empty();
        let before = std::mem::replace(&mut self.declared, show.transport.clone());
        let declared = self.declared.clone();
        // What is still the same may have been changed since on purpose.
        if declared.source != before.source {
            self.set_source(declared.source);
        }
        if declared.freewheel != before.freewheel {
            self.config.freewheel = declared.freewheel;
        }
        self.config.frame_rate = declared.frame_rate;
    }

    fn set_source(&mut self, source: ClockSource) {
        if source != self.config.source {
            self.config.source = source;
            self.follower = Follower::default();
            self.waiting = None;
            // Until there is timecode.
            self.playing &= !source.is_external();
            // Timecode decides where it is.
            if source.is_external() {
                self.clear_loop();
            }
        }
    }

    /// Follows a command, as of a time. Returns whether it is for the transport.
    pub fn execute(&mut self, command: &PlaybackCommand, time: f64) -> bool {
        let applies = |initial: bool| !initial || self.versions <= 1;
        let external = self.config.source.is_external();
        match command {
            PlaybackCommand::TransportPlay { initial } => {
                if applies(*initial) && !external {
                    self.advance(time);
                    if !self.playing {
                        self.playing = true;
                        self.change(time);
                    }
                }
            }
            PlaybackCommand::TransportPause { initial } => {
                if applies(*initial) && !external {
                    self.advance(time);
                    self.playing = false;
                    self.change(time);
                }
            }
            PlaybackCommand::TransportSeek { to, initial } => {
                if applies(*initial)
                    && !external
                    && let Ok(position) = to.resolve(&self.map)
                {
                    self.advance(time);
                    self.position = position;
                    self.moved = Some(position);
                    self.change(time);
                }
            }
            PlaybackCommand::TransportLoop { from, to } => {
                if !external && let Some(range) = self.resolve(from, to) {
                    self.looped = Some((from.clone(), to.clone()));
                    self.range = Some(range);
                }
            }
            PlaybackCommand::TransportClearLoop => self.clear_loop(),
            PlaybackCommand::TransportSource { source } => self.set_source(*source),
            PlaybackCommand::TransportFreewheel { seconds } => self.config.freewheel = *seconds,
            _ => return false,
        }
        true
    }

    /// A section of at least a frame, in seconds.
    fn resolve(&self, from: &TimeInput, to: &TimeInput) -> Option<(f64, f64)> {
        let (from, to) = (from.resolve(&self.map).ok()?, to.resolve(&self.map).ok()?);
        let frame = 1.0 / self.config.frame_rate.fps().max(1.0);
        (from >= 0.0 && to - from >= frame).then_some((from, to))
    }

    fn clear_loop(&mut self) {
        self.looped = None;
        self.range = None;
    }

    /// Is where it was. If it plays audio, it stays paused, as sound must not start by itself.
    pub fn restore(&mut self, saved: &SavedPlayback, time: f64) {
        self.set_source(saved.source);
        if saved.source.is_external() || !saved.position.is_finite() {
            return;
        }
        self.advance(time);
        self.position = saved.position.max(0.0);
        self.moved = Some(self.position);
        self.playing = saved.playing && saved.source != ClockSource::Audio;
        self.change(time);
    }

    /// It starts, stops or goes somewhere else.
    fn change(&mut self, time: f64) {
        self.epoch += 1;
        self.follower = Follower::default();
        let audio = self.config.source == ClockSource::Audio;
        // Otherwise, its start would not be heard.
        let wait = audio && self.playing && self.has_tracks && self.audio_available;
        self.waiting = wait.then_some(time + WAIT);
    }

    pub fn set_audio_available(&mut self, available: bool) {
        self.audio_available = available;
        if !available {
            self.waiting = None;
        }
    }

    /// Audio says what is heard, at a time that may be in the future.
    pub fn receive_audio(&mut self, at: f64, sample: &AudioSample) {
        if self.config.source != ClockSource::Audio
            || !self.playing
            || sample.epoch != self.epoch
            || !sample.position.is_finite()
        {
            return;
        }
        self.waiting = None;
        let sample = ClockSample {
            source: ClockSource::Audio,
            position: sample.position,
            running: true,
            interval: AUDIO.0,
            frame: AUDIO.1,
        };
        self.follower.receive(at, &sample);
    }

    /// A clock has said where it is, at a time.
    pub fn receive(&mut self, at: f64, sample: &ClockSample) {
        if sample.source == self.config.source
            && sample.position.is_finite()
            && self.follower.receive(at, sample) == Outcome::Moved
        {
            self.located = true;
        }
    }

    /// Brings the position up to date.
    fn advance(&mut self, time: f64) {
        let since = (time - self.last).max(0.0);
        self.last = self.last.max(time);
        if !self.config.source.is_external() {
            if self.waiting.is_some_and(|until| time > until) {
                self.waiting = None;
            }
            if self.playing && self.waiting.is_none() {
                let before = self.position;
                // Audio is as exact as it can be, but never goes back. If it stops, this carries on.
                self.position = match self.follower.position(time) {
                    Some(position) => position.max(self.position),
                    None => self.position + since,
                };
                // At the end of the loop, it goes back as if it was told to, and audio follows.
                if let Some((from, to)) = self.range
                    && before < to
                    && self.position >= to
                {
                    self.position = from;
                    self.moved = Some(from);
                    self.change(time);
                }
            }
            return;
        }
        self.follower.advance(time, self.config.freewheel);
        if let Some(position) = self.follower.position(time) {
            if std::mem::take(&mut self.located) {
                self.locate(position);
            }
            // Small corrections must not make anything happen twice.
            self.position = match self.moved.is_some() || !self.playing {
                true => position,
                false => position.max(self.position),
            };
        }
        self.playing = self.follower.is_running();
    }

    /// Timecode says that it is somewhere else.
    fn locate(&mut self, position: f64) {
        let ahead = position - self.position;
        if !self.follower.is_running() {
            self.moved = Some(position);
        } else if !self.playing || !(0.0..SKIP).contains(&ahead) {
            // It takes a moment until it is known.
            let start = (position - LATE).max(0.0);
            self.moved = Some(match ahead >= 0.0 {
                true => start.max(self.position.min(position)),
                false => start,
            });
        }
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    /// Moves on to the next frame.
    pub fn step(&mut self, time: f64) -> Step {
        self.advance(time);
        let before = self.step.to;
        let moved = self.moved.take().filter(|to| *to != before);
        self.step = Step {
            from: moved.unwrap_or(before),
            to: self.position,
            jumped: moved.is_some(),
            playing: self.playing,
        };
        self.step
    }

    /// How it is going to be at a time.
    pub fn status(&self, time: f64) -> TransportStatus {
        let external = self.config.source.is_external();
        let speed = match external {
            true => self.follower.speed(),
            false => 1.0,
        };
        let ahead = match self.playing && self.waiting.is_none() {
            true => (time - self.last).max(0.0) * speed,
            false => 0.0,
        };
        TransportStatus {
            source: self.config.source,
            frame_rate: self.config.frame_rate,
            position: self.position + ahead,
            playing: self.playing,
            epoch: self.epoch,
            waiting: self.waiting.is_some(),
            signal: match external {
                true => self.follower.signal(time),
                false => ClockSignal::None,
            },
            fired: 0,
            recent: VecDeque::new(),
            looped: self.range,
            tracks: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use iridian_core::{show::Declarations, transport::TimeInput};

    use super::*;

    fn show(source: ClockSource) -> ShowGraph {
        let transport = TransportConfig {
            source,
            ..Default::default()
        };
        let declarations = Declarations {
            transport,
            ..Default::default()
        };
        ShowGraph::build(&declarations).unwrap()
    }

    fn seek(to: f64) -> PlaybackCommand {
        PlaybackCommand::TransportSeek {
            to: TimeInput::Seconds(to),
            initial: false,
        }
    }

    const PLAY: PlaybackCommand = PlaybackCommand::TransportPlay { initial: false };
    const PAUSE: PlaybackCommand = PlaybackCommand::TransportPause { initial: false };

    #[test]
    fn it_plays_pauses_and_seeks() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Internal));
        assert_eq!(transport.step(5.0).to, 0.0);
        transport.execute(&PLAY, 10.0);
        assert_eq!(transport.step(10.0).to, 0.0);
        let step = transport.step(11.0);
        assert_eq!((step.from, step.to, step.jumped), (0.0, 1.0, false));
        assert_eq!(transport.status(11.5).position, 1.5);
        transport.execute(&seek(60.0), 12.0);
        let step = transport.step(12.0);
        assert_eq!((step.from, step.to, step.jumped), (60.0, 60.0, true));
        assert_eq!(transport.step(12.5).to, 60.5);
        transport.execute(&PAUSE, 13.0);
        assert_eq!(transport.step(13.0).to, 61.0);
        let step = transport.step(20.0);
        assert_eq!((step.to, step.playing), (61.0, false));
        assert_eq!(transport.status(30.0).timecode().to_string(), "00:01:01:00");
    }

    fn looped(from: f64, to: f64) -> PlaybackCommand {
        PlaybackCommand::TransportLoop {
            from: TimeInput::Seconds(from),
            to: TimeInput::Seconds(to),
        }
    }

    #[test]
    fn it_plays_a_loop_over_and_over() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&looped(2.0, 4.0), 0.0);
        assert_eq!(transport.status(0.0).looped, Some((2.0, 4.0)));
        transport.execute(&PLAY, 0.0);
        // Before the loop, it plays up to it, and into it.
        assert_eq!(transport.step(3.0).to, 3.0);
        // At its end, it goes back to its start, as if it was told to.
        let epoch = transport.status(3.0).epoch;
        let step = transport.step(4.1);
        assert_eq!((step.from, step.to, step.jumped), (2.0, 2.0, true));
        assert!(transport.status(4.1).epoch > epoch);
        assert_eq!(transport.step(5.1).to, 3.0);
        assert_eq!(transport.step(6.2).to, 2.0);
        // Once it is cleared, it plays on.
        transport.execute(&PlaybackCommand::TransportClearLoop, 6.2);
        assert!((transport.step(9.2).to - 5.0).abs() < 1e-9);
        assert_eq!(transport.status(9.2).looped, None);
    }

    #[test]
    fn a_loop_behind_it_waits_for_a_seek() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&seek(10.0), 0.0);
        transport.execute(&PLAY, 0.0);
        transport.execute(&looped(2.0, 4.0), 0.0);
        assert_eq!(transport.step(1.0).to, 11.0);
        transport.execute(&seek(3.5), 1.0);
        transport.step(1.0);
        assert_eq!(transport.step(1.6).to, 2.0);
    }

    #[test]
    fn there_is_no_loop_with_timecode_or_one_that_is_too_short() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&looped(4.0, 2.0), 0.0);
        transport.execute(&looped(2.0, 2.001), 0.0);
        assert_eq!(transport.status(0.0).looped, None);
        transport.execute(&looped(2.0, 4.0), 0.0);
        transport.adopt(&show(ClockSource::Mtc));
        assert_eq!(transport.status(0.0).looped, None);
        transport.execute(&looped(2.0, 4.0), 0.0);
        assert_eq!(transport.status(0.0).looped, None);
    }

    #[test]
    fn it_carries_on_when_the_code_changes() {
        let mut transport = Transport::default();
        // Before there is any code.
        transport.adopt(&ShowGraph::default());
        let play = PlaybackCommand::TransportPlay { initial: true };
        let start = PlaybackCommand::TransportSeek {
            to: TimeInput::Timecode("00:00:10:00".into()),
            initial: true,
        };
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&start, 0.0);
        transport.execute(&play, 0.0);
        assert_eq!(transport.step(1.0).to, 11.0);
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&start, 2.0);
        assert_eq!(transport.step(2.0).to, 12.0);
        transport.execute(&PAUSE, 2.0);
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&play, 3.0);
        assert!(!transport.step(3.0).playing);
    }

    #[test]
    fn a_source_that_was_changed_stays_until_the_code_says_otherwise() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Mtc));
        let source = ClockSource::Internal;
        transport.execute(&PlaybackCommand::TransportSource { source }, 1.0);
        transport.adopt(&show(ClockSource::Mtc));
        assert_eq!(transport.status(1.0).source, ClockSource::Internal);
        transport.adopt(&show(ClockSource::Ltc));
        assert_eq!(transport.status(1.0).source, ClockSource::Ltc);
    }

    #[test]
    fn it_follows_timecode() {
        let mut transport = Transport::default();
        transport.adopt(&show(ClockSource::Internal));
        transport.execute(&seek(5.0), 0.0);
        transport.execute(&PLAY, 0.0);
        transport.step(1.0);
        transport.adopt(&show(ClockSource::Mtc));
        // It stays where it is until there is some.
        let step = transport.step(2.0);
        assert_eq!((step.to, step.playing), (6.0, false));
        transport.execute(&PLAY, 2.0);
        transport.execute(&seek(99.0), 2.0);
        assert_eq!(transport.step(2.0).to, 6.0);

        let sample = |source, position| ClockSample {
            source,
            position,
            running: true,
            interval: 0.04,
            frame: 0.04,
        };
        transport.receive(2.0, &sample(ClockSource::Ltc, 500.0));
        assert_eq!(transport.step(2.1).to, 6.0);
        let mut last = 0.0;
        for i in 0..100 {
            let time = 3.0 + f64::from(i) * 0.04;
            transport.receive(time, &sample(ClockSource::Mtc, 100.0 + time));
            let step = transport.step(time + 0.01);
            assert!((step.to - 100.01 - time).abs() < 1e-3 && step.playing);
            assert_eq!(step.jumped, i == 0);
            assert!(step.to >= last);
            last = step.to;
        }
        // The last one was at 6.96.
        assert!((transport.step(7.5).to - 107.5).abs() < 1e-6);
        let held = transport.step(8.5);
        assert!((held.to - 107.96).abs() < 1e-6 && !held.playing && !held.jumped);
        assert_eq!(transport.step(20.0).to, held.to);
    }
}
