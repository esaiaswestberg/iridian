//! RDM through a USB interface. The line that it goes over is the one that has the channels, so the
//! output's thread sends a message now and then between two frames.

use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

use iridian_core::UniverseId;

use crate::{
    OutputError,
    rdm::{
        Heard, Line, Permit, RdmError, RdmTransport, Uid,
        message::{self, Message, Request},
        search,
    },
};

/// How long the output's thread may take to get to a message. Much longer than it should.
const TURN: Duration = Duration::from_secs(3);

/// What is expected after a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exchange {
    /// The answer of one device.
    Answer,
    /// That of any number of devices at once.
    Call,
    /// Nothing.
    Broadcast,
}

type Reply = Result<Option<Vec<u8>>, OutputError>;

pub(super) struct Job {
    pub exchange: Exchange,
    pub message: Vec<u8>,
    reply: SyncSender<Reply>,
}

impl Job {
    /// What came back, if anything did.
    pub fn done(self, reply: Reply) {
        let _ = self.reply.try_send(reply);
    }
}

/// Where messages wait until the output's thread gets to them.
#[derive(Clone, Default)]
pub(super) struct Queue(Arc<Mutex<Option<Job>>>);

impl Queue {
    /// The message to send next. Never waits.
    pub fn take(&self) -> Option<Job> {
        self.0.try_lock().ok()?.take()
    }
}

/// A connection to the devices on the first universe of an interface.
pub struct UsbRdm {
    queue: Queue,
    universe: UniverseId,
}

impl UsbRdm {
    pub(super) fn new(queue: Queue, universe: UniverseId) -> Self {
        Self { queue, universe }
    }

    fn exchange(
        &self,
        exchange: Exchange,
        request: &Request,
        permit: &Permit,
    ) -> Result<Option<Vec<u8>>, RdmError> {
        let (reply, replied) = mpsc::sync_channel(1);
        let job = Job {
            exchange,
            message: request.bytes(),
            reply,
        };
        *self.queue.0.lock().unwrap() = Some(job);
        let start = Instant::now();
        loop {
            match replied.recv_timeout(Duration::from_millis(50)) {
                Ok(reply) => return reply.map_err(|e| RdmError::Unavailable(e.to_string())),
                Err(RecvTimeoutError::Timeout)
                    if start.elapsed() < TURN && permit.check().is_ok() => {}
                Err(_) => {
                    // It must not be sent once nobody expects it any more.
                    self.queue.0.lock().unwrap().take();
                    permit.check()?;
                    return Err(RdmError::Unavailable("the interface is stuck".into()));
                }
            }
        }
    }
}

impl RdmTransport for UsbRdm {
    fn search(
        &mut self,
        permit: &Permit,
        found: &mut dyn FnMut(usize),
    ) -> Result<Vec<(UniverseId, Uid)>, RdmError> {
        let universe = self.universe;
        let mut line = Searching(self, permit);
        let uids = search(&mut line, permit, found)?;
        Ok(uids.into_iter().map(|uid| (universe, uid)).collect())
    }

    fn ask(
        &mut self,
        _: UniverseId,
        request: &Request,
        permit: &Permit,
    ) -> Result<Message, RdmError> {
        let bytes = self.exchange(Exchange::Answer, request, permit)?;
        let answer = bytes.and_then(|bytes| request.answer(&bytes));
        answer.ok_or(RdmError::NoAnswer)
    }
}

struct Searching<'a>(&'a mut UsbRdm, &'a Permit);

impl Line for Searching<'_> {
    fn call(&mut self, request: &Request) -> Result<Heard, RdmError> {
        let bytes = self.0.exchange(Exchange::Call, request, self.1)?;
        Ok(match bytes {
            None => Heard::Nothing,
            Some(bytes) => message::parse_found(&bytes).map_or(Heard::Noise, Heard::One),
        })
    }

    fn broadcast(&mut self, request: &Request) -> Result<(), RdmError> {
        self.0.exchange(Exchange::Broadcast, request, self.1)?;
        Ok(())
    }

    fn mute(&mut self, request: &Request) -> Result<bool, RdmError> {
        let bytes = self.0.exchange(Exchange::Answer, request, self.1)?;
        Ok(bytes.is_some_and(|bytes| request.answer(&bytes).is_some()))
    }
}
