//! USB-DMX interfaces.

mod devices;
mod open;
mod pro;
mod rdm;
mod udmx;

use std::time::{Duration, Instant};

use iridian_core::{Frame, Slots, UniverseId};

use devices::Device;
pub use devices::UsbKind;
pub use rdm::UsbRdm;
use rdm::{Exchange, Queue};

use crate::{OutputDriver, OutputError};

/// How often to look for an interface that is not there.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// An interface that accepts nothing for this long is taken to be gone.
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);

/// How many frames there are from one RDM message to the next, at least. They share the line.
const RDM_INTERVAL: u32 = 4;

/// An open interface.
trait Link: Send {
    /// Sends the universe of each port, in order. Ports without one are left alone.
    fn send(&mut self, ports: &[Option<&Slots>]) -> Result<(), OutputError>;

    /// Sends an RDM message on the first port, and returns what comes back, if anything does. It must not take much
    /// longer than a frame.
    fn exchange(&mut self, _: Exchange, _: &[u8]) -> Result<Option<Vec<u8>>, OutputError> {
        Err(OutputError("this type of interface cannot do RDM".into()))
    }
}

type Connect = Box<dyn FnMut() -> Result<Box<dyn Link>, OutputError> + Send>;

/// Sends to a USB interface, whenever it is plugged in.
pub struct UsbOutput {
    /// For each of the interface's ports.
    universes: Vec<UniverseId>,
    connect: Connect,
    link: Option<Box<dyn Link>>,
    /// Why there is no link, and when to try again.
    failed: Option<(String, Instant)>,
    has_rdm: bool,
    rdm: Queue,
    /// How many frames there have been since the last RDM message.
    frames: u32,
}

impl UsbOutput {
    /// `device` is a serial number, the path of a serial port, or `None` if any will do. Nothing is
    /// opened until there is something to send.
    pub fn new(kind: UsbKind, device: Option<String>, universes: Vec<UniverseId>) -> Self {
        let ports = universes.len();
        let connect = move || connect(kind, device.as_deref(), ports);
        let has_rdm = matches!(kind, UsbKind::EnttecPro | UsbKind::Dmxking);
        Self {
            has_rdm,
            ..Self::with(Box::new(connect), universes)
        }
    }

    fn with(connect: Connect, universes: Vec<UniverseId>) -> Self {
        Self {
            universes,
            connect,
            link: None,
            failed: None,
            has_rdm: false,
            rdm: Queue::default(),
            frames: 0,
        }
    }

    /// A connection to the devices on the first universe, if the interface can do that. It only works while the output
    /// is running.
    pub fn rdm(&self) -> Option<UsbRdm> {
        let universe = self.universes.first().filter(|_| self.has_rdm)?;
        Some(UsbRdm::new(self.rdm.clone(), *universe))
    }

    /// Does something with the interface, if it is there.
    fn with_link<T>(
        &mut self,
        action: impl FnOnce(&mut dyn Link) -> Result<T, OutputError>,
    ) -> Result<T, OutputError> {
        if let Some((error, retry)) = &self.failed
            && Instant::now() < *retry
        {
            return Err(OutputError(error.clone()));
        }
        let result = match &mut self.link {
            Some(link) => action(&mut **link),
            None => (self.connect)().and_then(|link| action(&mut **self.link.insert(link))),
        };
        self.failed = None;
        if let Err(error) = &result {
            self.link = None;
            self.failed = Some((error.to_string(), Instant::now() + RETRY_INTERVAL));
        }
        result
    }
}

impl OutputDriver for UsbOutput {
    fn universes(&self) -> &[UniverseId] {
        &self.universes
    }

    fn send(&mut self, frame: &Frame) -> Result<(), OutputError> {
        let slots = |id: &UniverseId| frame.universe(*id).map(|u| u.slots.clone());
        let ports: Vec<_> = self.universes.iter().map(slots).collect();
        let ports: Vec<_> = ports.iter().map(Option::as_deref).collect();
        self.with_link(|link| link.send(&ports))
    }

    fn after_frame(&mut self) {
        self.frames = self.frames.saturating_add(1);
        if self.frames >= RDM_INTERVAL
            && let Some(job) = self.rdm.take()
        {
            self.frames = 0;
            let reply = self.with_link(|link| link.exchange(job.exchange, &job.message));
            job.done(reply);
        }
    }

    /// Lets other programs use the interface.
    fn stop(&mut self) {
        self.link = None;
        self.failed = None;
    }
}

fn connect(
    kind: UsbKind,
    device: Option<&str>,
    ports: usize,
) -> Result<Box<dyn Link>, OutputError> {
    if kind == UsbKind::Udmx {
        return Ok(Box::new(udmx::UdmxLink::open(device)?));
    }
    let path = match device {
        Some(path) if path.starts_with('/') => path.to_owned(),
        _ => devices::choose(kind, device, &Device::serial()?)
            .map_err(OutputError)?
            .path
            .clone(),
    };
    Ok(match kind {
        UsbKind::OpenDmx => Box::new(open::OpenLink::open(&path)?),
        _ => Box::new(pro::ProLink::open(&path, kind, ports)?),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    };

    use iridian_core::UniverseFrame;

    use super::*;

    pub fn frame(universes: &[(u32, u8)]) -> Frame {
        let universes = universes.iter().map(|(id, first)| {
            let mut slots = [0; 512];
            slots[0] = *first;
            UniverseFrame {
                id: UniverseId::new(*id).unwrap(),
                slots: Arc::new(slots),
                changed_in: 0,
            }
        });
        Frame {
            universes: universes.collect(),
            ..Default::default()
        }
    }

    /// An interface that can be unplugged.
    #[derive(Clone, Default)]
    struct Fake {
        plugged: Arc<AtomicBool>,
        opened: Arc<AtomicUsize>,
        got: Arc<Mutex<Vec<Vec<Option<u8>>>>>,
    }

    impl Link for Fake {
        fn send(&mut self, ports: &[Option<&Slots>]) -> Result<(), OutputError> {
            if !self.plugged.load(SeqCst) {
                return Err(OutputError("unplugged".into()));
            }
            let first = ports.iter().map(|p| p.map(|slots| slots[0]));
            self.got.lock().unwrap().push(first.collect());
            Ok(())
        }
    }

    fn fake(universes: &[u32]) -> (Fake, UsbOutput) {
        let fake = Fake::default();
        let connect = {
            let fake = fake.clone();
            move || {
                fake.opened.fetch_add(1, SeqCst);
                match fake.plugged.load(SeqCst) {
                    true => Ok(Box::new(fake.clone()) as Box<dyn Link>),
                    false => Err(OutputError("not there".into())),
                }
            }
        };
        let universes = universes.iter().map(|id| UniverseId::new(*id).unwrap());
        let output = UsbOutput::with(Box::new(connect), universes.collect());
        (fake, output)
    }

    /// As if the time to retry had come.
    fn wait(output: &mut UsbOutput) {
        output.failed.as_mut().unwrap().1 = Instant::now();
    }

    #[test]
    fn an_interface_can_be_unplugged_and_plugged_in_again() {
        let (fake, mut output) = fake(&[1]);
        let error = output.send(&frame(&[(1, 10)])).unwrap_err();
        assert_eq!(error.to_string(), "not there");
        // It does not look again with every frame, but still says that it is failing.
        output.send(&frame(&[(1, 10)])).unwrap_err();
        assert_eq!(fake.opened.load(SeqCst), 1);

        fake.plugged.store(true, SeqCst);
        wait(&mut output);
        output.send(&frame(&[(1, 20)])).unwrap();
        output.send(&frame(&[(1, 30)])).unwrap();
        assert_eq!(fake.opened.load(SeqCst), 2);

        fake.plugged.store(false, SeqCst);
        let error = output.send(&frame(&[(1, 40)])).unwrap_err();
        assert_eq!(error.to_string(), "unplugged");

        fake.plugged.store(true, SeqCst);
        wait(&mut output);
        output.send(&frame(&[(1, 50)])).unwrap();
        assert_eq!(fake.opened.load(SeqCst), 3);
        let got = fake.got.lock().unwrap();
        assert_eq!(*got, [[Some(20)], [Some(30)], [Some(50)]]);
    }

    #[test]
    fn each_port_gets_its_universe() {
        let (fake, mut output) = fake(&[5, 2]);
        fake.plugged.store(true, SeqCst);
        output.send(&frame(&[(2, 20), (5, 50)])).unwrap();
        output.send(&frame(&[(2, 21)])).unwrap();
        let got = fake.got.lock().unwrap();
        assert_eq!(*got, [[Some(50), Some(20)], [None, Some(21)]]);
    }

    #[test]
    fn a_stopped_output_closes_the_interface() {
        let (fake, mut output) = fake(&[1]);
        fake.plugged.store(true, SeqCst);
        output.send(&frame(&[(1, 10)])).unwrap();
        output.stop();
        assert!(output.link.is_none());
        output.send(&frame(&[(1, 10)])).unwrap();
        assert_eq!(fake.opened.load(SeqCst), 2);
    }
}
