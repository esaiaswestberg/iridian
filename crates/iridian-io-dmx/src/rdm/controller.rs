//! Finds and asks devices in the background.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
};

use super::{Device, Gate, Permit, RdmError, RdmTransport, client::Client};

/// What is known about the devices of an output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RdmState {
    /// Whether devices are being looked for.
    pub searching: bool,
    /// How many that has found so far.
    pub found: usize,
    /// Whether it has been done.
    pub searched: bool,
    /// Why it could not be done.
    pub error: Option<String>,
    /// By universe and id.
    pub devices: Vec<Device>,
}

enum Command {
    Search,
}

struct Shared {
    state: Mutex<RdmState>,
    permit: Permit,
}

impl Shared {
    fn change<T>(&self, change: impl FnOnce(&mut RdmState) -> T) -> T {
        change(&mut self.state.lock().unwrap())
    }
}

/// Finds and asks the devices of an output, on a thread of its own. Nothing is sent until it is told to.
pub struct Controller {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

impl Controller {
    pub fn start(name: &str, transport: Box<dyn RdmTransport>, gate: Gate) -> io::Result<Self> {
        let (commands, received) = mpsc::channel();
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            permit: Permit::new(gate),
        });
        let mut worker = Worker {
            shared: shared.clone(),
            transport,
            transaction: 0,
        };
        std::thread::Builder::new()
            .name(format!("rdm {name}"))
            .spawn(move || worker.run(&received))?;
        Ok(Self { commands, shared })
    }

    pub fn state(&self) -> RdmState {
        self.shared.change(|state| state.clone())
    }

    /// Looks for devices, and asks them about themselves. This changes nothing on them.
    pub fn search(&self) {
        let already = self.shared.change(|state| {
            state.found = 0;
            std::mem::replace(&mut state.searching, true)
        });
        if !already {
            // The thread only ends after this is dropped.
            let _ = self.commands.send(Command::Search);
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // The thread ends by itself soon. Nobody has to wait for a device that does not answer.
        self.shared.permit.cancel();
    }
}

struct Worker {
    shared: Arc<Shared>,
    transport: Box<dyn RdmTransport>,
    transaction: u8,
}

impl Worker {
    fn run(&mut self, commands: &Receiver<Command>) {
        while let Ok(command) = commands.recv() {
            if self.shared.permit.check() == Err(RdmError::Cancelled) {
                return;
            }
            match command {
                Command::Search => {
                    let result = catch_unwind(AssertUnwindSafe(|| self.search()));
                    let result =
                        result.unwrap_or_else(|_| Err(RdmError::Unavailable("it crashed".into())));
                    self.shared.change(|state| {
                        state.searching = false;
                        state.searched |= result.is_ok();
                        state.error = result.err().map(|error| error.to_string());
                    });
                }
            }
        }
    }

    fn search(&mut self) -> Result<(), RdmError> {
        let shared = self.shared.clone();
        shared.permit.check()?;
        let mut found = |count| shared.change(|state| state.found = count);
        let mut found = self.transport.search(&shared.permit, &mut found)?;
        found.sort();
        let devices = shared.change(|state| {
            // What is known about a device stays until it has been asked again.
            let mut old = std::mem::take(&mut state.devices);
            state.devices = found
                .into_iter()
                .map(|(universe, uid)| {
                    let same = |d: &Device| d.uid == uid && d.universe == universe;
                    match old.iter().position(same) {
                        Some(i) => old.swap_remove(i),
                        None => Device::new(universe, uid),
                    }
                })
                .collect();
            state.devices.clone()
        });
        for device in devices {
            self.read(device);
            shared.permit.check()?;
        }
        Ok(())
    }

    fn read(&mut self, mut device: Device) {
        let mut client = Client {
            transport: &mut *self.transport,
            permit: &self.shared.permit,
            transaction: &mut self.transaction,
            universe: device.universe,
            uid: device.uid,
        };
        device.read(&mut client);
        self.shared.change(|state| {
            let same = |d: &&mut Device| d.uid == device.uid && d.universe == device.universe;
            if let Some(old) = state.devices.iter_mut().find(same) {
                *old = device;
            }
        });
    }
}
