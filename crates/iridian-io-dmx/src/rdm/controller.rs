//! Finds and asks devices in the background.

use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
};

use iridian_core::UniverseId;

use super::{Device, Gate, Permit, RdmError, RdmTransport, Setting, Uid, client::Client};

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
    Read(UniverseId, Uid),
    Set(UniverseId, Uid, Setting),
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

impl Controller {
    /// Asks a device about itself again.
    pub fn read(&self, universe: UniverseId, uid: Uid) -> Result<(), String> {
        self.tell(universe, uid, |_| Ok(Command::Read(universe, uid)))
    }

    /// Changes something on a device. If that fails later, it has a problem.
    pub fn set(&self, universe: UniverseId, uid: Uid, setting: Setting) -> Result<(), String> {
        self.tell(universe, uid, |device| {
            device.check(&setting)?;
            Ok(Command::Set(universe, uid, setting))
        })
    }

    fn tell(
        &self,
        universe: UniverseId,
        uid: Uid,
        command: impl FnOnce(&Device) -> Result<Command, String>,
    ) -> Result<(), String> {
        let command = self.shared.change(|state| {
            let device = find(state, universe, uid).ok_or("This device is not there any more")?;
            let command = command(device)?;
            device.busy += 1;
            Ok::<_, String>(command)
        })?;
        let _ = self.commands.send(command);
        Ok(())
    }
}

fn find(state: &mut RdmState, universe: UniverseId, uid: Uid) -> Option<&mut Device> {
    let mut devices = state.devices.iter_mut();
    devices.find(|device| device.uid == uid && device.universe == universe)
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
                Command::Read(universe, uid) => {
                    self.with_device(universe, uid, |device, client| device.read(client));
                    self.done(universe, uid);
                }
                Command::Set(universe, uid, setting) => {
                    self.with_device(universe, uid, |device, client| device.set(client, &setting));
                    self.done(universe, uid);
                }
            }
        }
    }

    fn done(&self, universe: UniverseId, uid: Uid) {
        self.shared.change(|state| {
            if let Some(device) = find(state, universe, uid) {
                device.busy = device.busy.saturating_sub(1);
            }
        });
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
            self.with_device(device.universe, device.uid, |device, client| {
                device.read(client)
            });
            shared.permit.check()?;
        }
        Ok(())
    }

    /// Does something with a device, and remembers what is known about it then.
    fn with_device(
        &mut self,
        universe: UniverseId,
        uid: Uid,
        action: impl FnOnce(&mut Device, &mut Client),
    ) {
        let known = self
            .shared
            .change(|state| find(state, universe, uid).cloned());
        let Some(mut device) = known else { return };
        let mut client = Client {
            transport: &mut *self.transport,
            permit: &self.shared.permit,
            transaction: &mut self.transaction,
            universe,
            uid,
        };
        let done = catch_unwind(AssertUnwindSafe(|| action(&mut device, &mut client)));
        if done.is_err() {
            device.problem = Some(RdmError::Unavailable("it crashed".into()));
        }
        self.shared.change(|state| {
            if let Some(old) = find(state, universe, uid) {
                // More may have been asked of it meanwhile.
                device.busy = old.busy;
                *old = device;
            }
        });
    }
}
