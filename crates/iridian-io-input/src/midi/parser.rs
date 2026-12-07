//! Takes a stream of bytes apart into messages.

/// More than any device has a reason to send at once.
const LONGEST: usize = 1 << 16;

/// Finds the messages in a stream of bytes.
#[derive(Default)]
pub struct Parser {
    /// What there is of the current message, from its status byte.
    message: Vec<u8>,
    /// Whether only what others follow is wanted: clock, timecode and the like.
    only_sync: bool,
}

impl Parser {
    /// Finds clock ticks and the like, which are left out otherwise.
    pub fn for_sync() -> Self {
        Self {
            only_sync: true,
            ..Self::default()
        }
    }

    /// Calls `on_message` with every message that is complete. Clock ticks, timecode and active sensing
    /// are left out, as there are lots of them.
    pub fn parse(&mut self, bytes: &[u8], mut on_message: impl FnMut(&[u8])) {
        let only_sync = self.only_sync;
        // Parts of timecode.
        let mut on_message = |message: &[u8]| {
            if only_sync || message[0] != 0xF1 {
                on_message(message);
            }
        };
        for &byte in bytes {
            match byte {
                0xFE => {}
                0xF8 if !only_sync => {}
                // These can be in the middle of others.
                0xF8.. => on_message(&[byte]),
                0xF7 if self.message.first() == Some(&0xF0) => {
                    self.message.push(byte);
                    on_message(&self.message);
                    self.message.clear();
                }
                0x80.. => {
                    self.message.clear();
                    self.message.push(byte);
                    self.finish(&mut on_message);
                }
                // Data that belongs to nothing.
                _ if self.message.is_empty() => {}
                _ if self.message.len() == LONGEST => self.message.clear(),
                _ => {
                    self.message.push(byte);
                    self.finish(&mut on_message);
                }
            }
        }
    }

    fn finish(&mut self, on_message: &mut impl FnMut(&[u8])) {
        let status = self.message[0];
        let length = match status {
            0xC0..=0xDF | 0xF1 | 0xF3 => 2,
            0x80..=0xEF | 0xF2 => 3,
            0xF0 => return,
            _ => 1,
        };
        if self.message.len() < length {
            return;
        }
        if status != 0xF7 {
            on_message(&self.message);
        }
        // Another one of a channel may follow without its status byte.
        let keep = usize::from(status < 0xF0);
        self.message.truncate(keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(parts: &[&[u8]]) -> Vec<Vec<u8>> {
        let mut parser = Parser::default();
        let mut messages = Vec::new();
        for part in parts {
            parser.parse(part, |message| messages.push(message.to_vec()));
        }
        messages
    }

    #[test]
    fn messages_are_found() {
        let messages = parse(&[&[0x90, 60, 100, 0xC3, 7, 0xB0, 1, 2]]);
        assert_eq!(messages, [&[0x90, 60, 100][..], &[0xC3, 7], &[0xB0, 1, 2]]);
    }

    #[test]
    fn messages_can_be_split_and_share_a_status_byte() {
        let messages = parse(&[&[0x90, 60], &[100, 61], &[0, 62, 1]]);
        assert_eq!(messages, [[0x90, 60, 100], [0x90, 61, 0], [0x90, 62, 1]]);
    }

    #[test]
    fn real_time_messages_can_be_anywhere() {
        let messages = parse(&[&[0x90, 0xF8, 60, 0xFA, 100, 0xFE]]);
        assert_eq!(messages, [&[0xFA][..], &[0x90, 60, 100]]);
    }

    #[test]
    fn what_others_follow_is_only_found_if_it_is_wanted() {
        let bytes = [0xF8, 0xF1, 0x34, 0xF2, 1, 2, 0xFC];
        assert_eq!(parse(&[&bytes]), [&[0xF2, 1, 2][..], &[0xFC]]);
        let mut found = Vec::new();
        Parser::for_sync().parse(&bytes, |message| found.push(message.to_vec()));
        let expected = [&[0xF8][..], &[0xF1, 0x34], &[0xF2, 1, 2], &[0xFC]];
        assert_eq!(found, expected);
    }

    #[test]
    fn long_messages_are_put_together() {
        let messages = parse(&[&[0xF0, 1, 2], &[3, 0xF8], &[4, 0xF7, 0xF0, 1, 0x80, 1, 2]]);
        assert_eq!(messages, [&[0xF0, 1, 2, 3, 4, 0xF7][..], &[0x80, 1, 2]]);
    }

    #[test]
    fn nonsense_is_ignored() {
        let endless = vec![1; LONGEST * 3];
        assert!(parse(&[&[1, 2, 3, 0xF7, 5, 0xF0], &endless, &[0xF7]]).is_empty());
    }
}
