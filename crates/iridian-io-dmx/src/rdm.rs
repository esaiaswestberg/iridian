//! RDM: finding devices on DMX lines and asking them about themselves. See docs/adr/0023-rdm.md.

mod client;
mod controller;
mod device;
pub mod message;
mod search;
#[cfg(any(test, feature = "simulator"))]
pub mod simulator;
mod status;
mod uid;

use std::{
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use iridian_core::UniverseId;

pub use controller::{Controller, RdmState};
pub use device::{Device, DeviceInfo, Personality, Setting};
pub(crate) use search::{Heard, Line, search};
pub use status::{Sensor, Severity, StatusMessage};
pub use uid::Uid;

use message::{Message, Request};

/// Why a device could not be asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RdmError {
    #[error("it does not answer")]
    NoAnswer,
    /// It answered that it will not.
    #[error("the device refused: {}", message::refusal(*.0))]
    Refused(u16),
    #[error("its answer makes no sense")]
    Nonsense,
    /// It said that it would.
    #[error("the device did not change it")]
    Ignored,
    /// There is no way to ask anything at the moment.
    #[error("{0}")]
    Unavailable(String),
    /// Nobody wants to know any more.
    #[error("it was cancelled")]
    Cancelled,
}

/// A connection to the devices on one or several universes.
///
/// It is used on a thread of its own, so it may wait, but must stop soon once it has no permit.
pub trait RdmTransport: Send {
    /// Finds all devices. `found` is called with how many there are so far.
    fn search(
        &mut self,
        permit: &Permit,
        found: &mut dyn FnMut(usize),
    ) -> Result<Vec<(UniverseId, Uid)>, RdmError>;

    /// Sends a request to a device once, and waits for the answer.
    fn ask(
        &mut self,
        universe: UniverseId,
        request: &Request,
        permit: &Permit,
    ) -> Result<Message, RdmError>;
}

/// Says whether an output may send.
pub type Gate = Arc<dyn Fn() -> bool + Send + Sync>;

/// Whether to go on.
pub struct Permit {
    cancelled: AtomicBool,
    gate: Gate,
}

impl Permit {
    pub(crate) fn new(gate: Gate) -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            gate,
        }
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    /// Fails if not.
    pub fn check(&self) -> Result<(), RdmError> {
        if self.cancelled.load(Relaxed) {
            return Err(RdmError::Cancelled);
        }
        match (self.gate)() {
            true => Ok(()),
            false => Err(RdmError::Unavailable("the output is off".into())),
        }
    }

    /// Waits, unless it should stop.
    pub fn sleep(&self, time: Duration) -> Result<(), RdmError> {
        let end = Instant::now() + time;
        loop {
            self.check()?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
        }
    }
}

/// Who we are. The manufacturer is one of those that are for prototypes, so the rest is random.
static OURSELVES: LazyLock<Uid> = LazyLock::new(|| {
    let random = uuid::Uuid::new_v4().as_u128() as u32;
    Uid::new(0x7ff0, random.clamp(1, u32::MAX - 1))
});
