//! Asks a device about things, and does not give up at once.

use std::time::Duration;

use iridian_core::UniverseId;

use super::{
    Permit, RdmError, RdmTransport, Uid,
    message::{self, Class, Message, Request},
};

/// How often something is asked before a device counts as not answering.
const TRIES: usize = 3;
/// The longest that a device can have us wait at once, and how often.
const MAX_WAIT: Duration = Duration::from_secs(5);
const MAX_WAITS: usize = 5;
/// Nothing that is asked here has an answer longer than this.
const MAX_ANSWER: usize = 16 * 1024;

pub struct Client<'a> {
    pub transport: &'a mut dyn RdmTransport,
    pub permit: &'a Permit,
    pub transaction: &'a mut u8,
    pub universe: UniverseId,
    pub uid: Uid,
}

impl Client<'_> {
    pub fn get(&mut self, pid: u16, data: &[u8]) -> Result<Vec<u8>, RdmError> {
        let mut result = Vec::new();
        let mut waits = 0;
        loop {
            let (answer, tries) = self.ask(Class::Get, pid, data)?;
            if tries > 1 && !result.is_empty() {
                // A part of the answer got lost, and there is no way to get it again.
                return Err(RdmError::Nonsense);
            }
            match answer.kind {
                message::ACK => {
                    result.extend(answer.data);
                    return Ok(result);
                }
                // The same question gets the rest.
                message::ACK_OVERFLOW => {
                    result.extend(answer.data);
                    if result.len() > MAX_ANSWER {
                        return Err(RdmError::Nonsense);
                    }
                }
                // It can be asked for its queued messages later, but asking again is simpler.
                message::ACK_TIMER if waits < MAX_WAITS => {
                    waits += 1;
                    self.wait(&answer)?;
                }
                _ => return Err(failure(&answer)),
            }
        }
    }

    pub fn set(&mut self, pid: u16, data: &[u8]) -> Result<(), RdmError> {
        // All devices at once would do the same thing.
        if self.uid.is_broadcast() {
            return Err(RdmError::Nonsense);
        }
        // Being told twice does no harm, if it was only the answer that got lost.
        let (answer, _) = self.ask(Class::Set, pid, data)?;
        match answer.kind {
            message::ACK => Ok(()),
            // Whether it has worked shows when it is read.
            message::ACK_TIMER => self.wait(&answer),
            _ => Err(failure(&answer)),
        }
    }

    /// Waits for as long as a device says.
    fn wait(&self, answer: &Message) -> Result<(), RdmError> {
        let tenths = match answer.data[..] {
            [high, low] => u16::from_be_bytes([high, low]),
            _ => 1,
        };
        let time = Duration::from_millis(100) * u32::from(tenths);
        self.permit.sleep(time.min(MAX_WAIT))
    }

    /// Asks until there is an answer of any kind. Also says how often it took.
    fn ask(&mut self, class: Class, pid: u16, data: &[u8]) -> Result<(Message, usize), RdmError> {
        for tries in 1..=TRIES {
            self.permit.check()?;
            *self.transaction = self.transaction.wrapping_add(1);
            let request = Request {
                to: self.uid,
                transaction: *self.transaction,
                class,
                pid,
                data: data.to_vec(),
            };
            match self.transport.ask(self.universe, &request, self.permit) {
                Err(RdmError::NoAnswer) => {}
                result => return result.map(|answer| (answer, tries)),
            }
        }
        Err(RdmError::NoAnswer)
    }
}

/// What is wrong if a device has not done what it was asked.
fn failure(answer: &Message) -> RdmError {
    match (answer.kind, &answer.data[..]) {
        (message::NACK, [high, low]) => RdmError::Refused(u16::from_be_bytes([*high, *low])),
        (message::ACK_TIMER, _) => RdmError::NoAnswer,
        _ => RdmError::Nonsense,
    }
}
