//! Timecode, as in films and on stage: hours, minutes, seconds and frames.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How many frames there are in a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TimecodeRate {
    #[serde(rename = "24")]
    F24,
    #[default]
    #[serde(rename = "25")]
    F25,
    /// 29.97, with some numbers left out so that timecode stays close to the clock on the wall.
    #[serde(rename = "29.97df")]
    F2997Drop,
    #[serde(rename = "30")]
    F30,
}

/// The numbers that are left out at the start of every minute, except for each tenth.
const DROPPED: u64 = 2;

impl TimecodeRate {
    /// How many numbers there are for frames.
    pub fn base(self) -> u64 {
        match self {
            Self::F24 => 24,
            Self::F25 => 25,
            Self::F2997Drop | Self::F30 => 30,
        }
    }

    /// Frames per second.
    pub fn fps(self) -> f64 {
        match self {
            Self::F2997Drop => 30_000.0 / 1001.0,
            _ => self.base() as f64,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::F24 => "24",
            Self::F25 => "25",
            Self::F2997Drop => "29.97df",
            Self::F30 => "30",
        }
    }
}

impl fmt::Display for TimecodeRate {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timecode {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    pub rate: TimecodeRate,
}

impl Timecode {
    /// Nothing if there is no such timecode.
    pub fn new(
        rate: TimecodeRate,
        hours: u8,
        minutes: u8,
        seconds: u8,
        frames: u8,
    ) -> Option<Self> {
        let exists = hours < 24 && minutes < 60 && seconds < 60 && u64::from(frames) < rate.base();
        let dropped = rate == TimecodeRate::F2997Drop
            && u64::from(frames) < DROPPED
            && seconds == 0
            && !minutes.is_multiple_of(10);
        (exists && !dropped).then_some(Self {
            hours,
            minutes,
            seconds,
            frames,
            rate,
        })
    }

    /// Reads `HH:MM:SS:FF`. The last separator can be a semicolon or a dot as well.
    pub fn parse(text: &str, rate: TimecodeRate) -> Result<Self, String> {
        let wrong = || format!("'{text}' is not a timecode like '00:01:30:00'");
        let (rest, frames) = text.rsplit_once([':', ';', '.']).ok_or_else(wrong)?;
        let parts: Vec<_> = rest.split(':').chain([frames]).collect();
        let [hours, minutes, seconds, frames] = parts[..] else {
            return Err(wrong());
        };
        let number = |part: &str| match part.len() {
            1 | 2 if part.bytes().all(|b| b.is_ascii_digit()) => part.parse().ok(),
            _ => None,
        };
        let read = || {
            Some([
                number(hours)?,
                number(minutes)?,
                number(seconds)?,
                number(frames)?,
            ])
        };
        let [hours, minutes, seconds, frames] = read().ok_or_else(wrong)?;
        Self::new(rate, hours, minutes, seconds, frames)
            .ok_or_else(|| format!("There is no timecode '{text}' at {rate} frames per second"))
    }

    /// How many frames it is from the start.
    pub fn frame(self) -> u64 {
        let minutes = u64::from(self.hours) * 60 + u64::from(self.minutes);
        let seconds = minutes * 60 + u64::from(self.seconds);
        let numbered = seconds * self.rate.base() + u64::from(self.frames);
        match self.rate {
            TimecodeRate::F2997Drop => numbered - DROPPED * (minutes - minutes / 10),
            _ => numbered,
        }
    }

    /// In seconds from the start.
    pub fn position(self) -> f64 {
        self.frame() as f64 / self.rate.fps()
    }

    /// The timecode of a number of frames from the start.
    pub fn of_frame(frame: u64, rate: TimecodeRate) -> Self {
        let mut number = frame;
        if rate == TimecodeRate::F2997Drop {
            let minute = rate.base() * 60 - DROPPED;
            let ten_minutes = minute * 10 + DROPPED;
            number += DROPPED * 9 * (frame / ten_minutes);
            // The first minute of ten is longer.
            if let Some(after) = (frame % ten_minutes).checked_sub(minute + DROPPED) {
                number += DROPPED * (after / minute + 1);
            }
        }
        let base = rate.base();
        let part = |unit: u64, count: u64| (number / unit % count) as u8;
        Self {
            hours: part(base * 3600, 24),
            minutes: part(base * 60, 60),
            seconds: part(base, 60),
            frames: part(1, base),
            rate,
        }
    }

    /// The timecode at a position in seconds. Starts over after a day.
    pub fn at(position: f64, rate: TimecodeRate) -> Self {
        // Positions are not exact, and a frame that has just begun must not be the one before.
        let frame = (position.max(0.0) * rate.fps() + 1e-4).floor();
        Self::of_frame(frame as u64, rate)
    }
}

impl fmt::Display for Timecode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self {
            hours,
            minutes,
            seconds,
            frames,
            ..
        } = self;
        write!(f, "{hours:02}:{minutes:02}:{seconds:02}:{frames:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [TimecodeRate; 4] = [
        TimecodeRate::F24,
        TimecodeRate::F25,
        TimecodeRate::F2997Drop,
        TimecodeRate::F30,
    ];

    #[test]
    fn every_frame_of_a_day_has_its_own_timecode() {
        for rate in RATES {
            let last = Timecode::new(rate, 23, 59, 59, rate.base() as u8 - 1).unwrap();
            for frame in 0..=last.frame() {
                let timecode = Timecode::of_frame(frame, rate);
                let Timecode {
                    hours,
                    minutes,
                    seconds,
                    frames,
                    ..
                } = timecode;
                assert_eq!(timecode.frame(), frame);
                let again = Timecode::new(rate, hours, minutes, seconds, frames);
                assert_eq!(again, Some(timecode));
            }
            assert_eq!(Timecode::of_frame(last.frame(), rate), last);
        }
    }

    #[test]
    fn positions_are_exact() {
        for rate in RATES {
            for frame in (0..2_000_000).step_by(997) {
                let timecode = Timecode::of_frame(frame, rate);
                assert_eq!(Timecode::at(timecode.position(), rate), timecode);
            }
        }
        let position = |text, rate| Timecode::parse(text, rate).unwrap().position();
        assert_eq!(position("01:00:30:05", TimecodeRate::F25), 3630.2);
        // Less than a frame off after an hour.
        let hour = position("01:00:00;00", TimecodeRate::F2997Drop);
        assert!((hour - 3600.0).abs() < 1.0 / 29.97, "{hour}");
        assert_eq!(Timecode::at(-1.0, TimecodeRate::F25), Timecode::default());
    }

    #[test]
    fn drop_frame_leaves_numbers_out() {
        let parse = |text| Timecode::parse(text, TimecodeRate::F2997Drop);
        let next = |text| {
            let frame = parse(text).unwrap().frame() + 1;
            Timecode::of_frame(frame, TimecodeRate::F2997Drop).to_string()
        };
        assert_eq!(next("00:00:59:29"), "00:01:00:02");
        assert_eq!(next("00:09:59:29"), "00:10:00:00");
        assert_eq!(next("00:08:59:29"), "00:09:00:02");
        let message = "There is no timecode '00:01:00:01' at 29.97df frames per second";
        assert_eq!(parse("00:01:00:01").unwrap_err(), message);
    }

    #[test]
    fn nonsense_is_not_timecode() {
        for text in [
            "",
            "1",
            "00:00:00",
            "00:00:00:25",
            "00:60:00:00",
            "24:00:00:00",
            "00:00:00:00:00",
            "0a:00:00:00",
            "00:00:+1:00",
            "00:00;00:00",
        ] {
            assert!(Timecode::parse(text, TimecodeRate::F25).is_err(), "{text}");
        }
    }
}
