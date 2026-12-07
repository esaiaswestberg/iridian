//! MIDI timecode.

/// Finds the time in messages of MIDI timecode.
#[derive(Debug, Default)]
pub struct MidiTimecode {
    /// The parts of a time, each of which is in a message of its own.
    parts: [u8; 8],
    /// How many have come in order.
    count: usize,
    /// The last one, from 0 to 7.
    last: Option<u8>,
    /// Whether they come from the last to the first.
    backwards: bool,
    /// The last time that was complete, and how many messages have come since.
    time: Option<(TimecodeParts, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimecodeParts {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    /// 24, 25, 29.97 (drop-frame) or 30 frames per second, from 0 to 3.
    pub rate: u8,
}

/// What is known after a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimecodeFound {
    pub time: TimecodeParts,
    /// How much later it is, in quarters of a frame.
    pub quarters: u32,
    /// Whether it goes on from there. Otherwise, it has gone there.
    pub running: bool,
}

impl MidiTimecode {
    /// Takes a message.
    pub fn receive(&mut self, message: &[u8]) -> Option<TimecodeFound> {
        match *message {
            [0xF1, data] => self.quarter_frame(data >> 4 & 7, data & 0xF),
            [0xF0, 0x7F, _, 1, 1, hours, minutes, seconds, frames, 0xF7] => {
                *self = Self::default();
                Some(TimecodeFound {
                    time: TimecodeParts {
                        hours: hours & 0x1F,
                        minutes,
                        seconds,
                        frames,
                        rate: hours >> 5 & 3,
                    },
                    quarters: 0,
                    running: false,
                })
            }
            _ => None,
        }
    }

    fn quarter_frame(&mut self, part: u8, value: u8) -> Option<TimecodeFound> {
        let step = self.last.map(|last| (part + 8 - last) % 8);
        self.last = Some(part);
        let backwards = match step {
            Some(1) => false,
            Some(7) => true,
            // Some are missing.
            _ => {
                self.count = 0;
                self.time = None;
                self.backwards
            }
        };
        if backwards != self.backwards {
            self.backwards = backwards;
            self.count = 0;
            self.time = None;
        }
        let first = if backwards { 7 } else { 0 };
        if part == first {
            self.count = 0;
        }
        self.parts[usize::from(part)] = value;
        self.count += 1;
        if self.count == 8 && part == 7 - first {
            self.count = 0;
            let [f, g, s, t, m, n, h, i] = self.parts;
            let time = TimecodeParts {
                hours: h | (i & 1) << 4,
                minutes: m | n << 4,
                seconds: s | t << 4,
                frames: f | g << 4,
                rate: i >> 1 & 3,
            };
            if backwards {
                return Some(TimecodeFound {
                    time,
                    quarters: 0,
                    running: false,
                });
            }
            // It is the time of its first part.
            self.time = Some((time, 7));
        } else if let Some((_, quarters)) = &mut self.time {
            *quarters += 1;
        }
        self.time.map(|(time, quarters)| TimecodeFound {
            time,
            quarters,
            running: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: TimecodeParts = TimecodeParts {
        hours: 23,
        minutes: 45,
        seconds: 59,
        frames: 28,
        rate: 3,
    };

    /// The messages for a time, as bytes.
    fn messages(time: TimecodeParts) -> [[u8; 2]; 8] {
        let TimecodeParts {
            hours,
            minutes,
            seconds,
            frames,
            rate,
        } = time;
        let parts = [frames, seconds, minutes, hours | rate << 5];
        std::array::from_fn(|i| {
            let part = parts[i / 2] >> (4 * (i % 2)) & 0xF;
            [0xF1, (i as u8) << 4 | part]
        })
    }

    #[test]
    fn quarter_frames_are_put_together() {
        let mut decoder = MidiTimecode::default();
        // It starts somewhere in the middle.
        for message in &messages(TIME)[3..] {
            assert_eq!(decoder.receive(message), None);
        }
        let all = messages(TIME);
        for message in &all[..7] {
            assert_eq!(decoder.receive(message), None);
        }
        let found = |quarters| {
            Some(TimecodeFound {
                time: TIME,
                quarters,
                running: true,
            })
        };
        assert_eq!(decoder.receive(&all[7]), found(7));
        let next = TimecodeParts { frames: 30, ..TIME };
        for (i, message) in messages(next)[..7].iter().enumerate() {
            assert_eq!(decoder.receive(message), found(8 + i as u32));
        }
        let last = decoder.receive(&messages(next)[7]).unwrap();
        assert_eq!((last.time, last.quarters), (next, 7));
    }

    #[test]
    fn missing_messages_are_noticed() {
        let mut decoder = MidiTimecode::default();
        for message in messages(TIME).iter().chain(&messages(TIME)[..3]) {
            decoder.receive(message);
        }
        for message in &messages(TIME)[4..] {
            assert_eq!(decoder.receive(message), None);
        }
    }

    #[test]
    fn it_can_go_somewhere_else_and_backwards() {
        let mut decoder = MidiTimecode::default();
        let full = [0xF0, 0x7F, 0x7F, 1, 1, 23 | 3 << 5, 45, 59, 28, 0xF7];
        let expected = Some(TimecodeFound {
            time: TIME,
            quarters: 0,
            running: false,
        });
        assert_eq!(decoder.receive(&full), expected);
        let mut found = None;
        for message in messages(TIME)
            .iter()
            .rev()
            .chain(messages(TIME).iter().rev())
        {
            found = decoder.receive(message).or(found);
        }
        assert_eq!(found, expected);
    }
}
