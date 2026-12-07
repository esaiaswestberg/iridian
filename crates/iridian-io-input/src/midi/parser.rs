//! Takes a stream of bytes apart into messages.

/// More than any device has a reason to send at once.
const LONGEST: usize = 1 << 16;

/// Finds the messages in a stream of bytes.
#[derive(Default)]
pub struct Parser {
    /// What there is of the current message, from its status byte.
    message: Vec<u8>,
}

impl Parser {
    /// Calls `on_message` with every message that is complete. Clock ticks and active sensing are left
    /// out, as there are lots of them.
    pub fn parse(&mut self, bytes: &[u8], mut on_message: impl FnMut(&[u8])) {
        for &byte in bytes {
            match byte {
                0xF8 | 0xFE => {}
                // These can be in the middle of others.
                0xF9.. => on_message(&[byte]),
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
