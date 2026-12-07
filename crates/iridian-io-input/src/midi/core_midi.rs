//! MIDI on macOS.

use std::{
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use core_foundation::runloop::{CFRunLoop, kCFRunLoopDefaultMode};
use coremidi::{
    Client, Destination, Destinations, InputPort, Notification, Object, OutputPort, PacketBuffer,
    Properties, Source, Sources,
};

use super::{Device, Event, Matcher, OnEvent, OnSync, Parser, Request};

/// The connection to the system. It only tells one thread of the app that devices have come or gone:
/// the first that has ever asked, as long as that runs a loop.
struct Hub {
    client: Result<Client, i32>,
    listeners: Mutex<Vec<Sender<Request>>>,
}

fn hub() -> &'static Hub {
    static HUB: OnceLock<Hub> = OnceLock::new();
    HUB.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let client = Client::new_with_notifications("Iridian", |_: &Notification| {
                // Nobody can have been told of it before it was there.
                if let Some(hub) = HUB.get() {
                    let mut listeners = hub.listeners.lock().unwrap();
                    listeners.retain(|listener| listener.send(Request::Scan).is_ok());
                }
            });
            let _ = tx.send(client);
            loop {
                let mode = unsafe { kCFRunLoopDefaultMode };
                CFRunLoop::run_in_mode(mode, Duration::from_secs(3600), false);
                // In case there is nothing to wait for.
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let spawned = std::thread::Builder::new()
            .name("midi devices".into())
            .spawn(run);
        let client = match spawned {
            Ok(_) => rx.recv().unwrap_or(Err(-1)),
            Err(_) => Err(-1),
        };
        Hub {
            client,
            listeners: Mutex::default(),
        }
    })
}

pub fn run(requests: Sender<Request>, received: &Receiver<Request>, on_event: OnEvent) {
    let hub = hub();
    let client = match &hub.client {
        Ok(client) => client,
        Err(status) => {
            return on_event(Event::Problem(format!(
                "MIDI is not available (error {status})"
            )));
        }
    };
    let output = match client.output_port("Iridian") {
        Ok(output) => output,
        Err(status) => {
            return on_event(Event::Problem(format!(
                "MIDI cannot be sent (error {status})"
            )));
        }
    };
    hub.listeners.lock().unwrap().push(requests);
    let mut connections = Connections {
        client,
        output,
        on_event,
        devices: Vec::new(),
    };
    while let Ok(request) = received.recv() {
        match request {
            Request::Devices(devices) => connections.set_devices(devices),
            Request::Send { device, data } => connections.send(&device, &data),
            Request::Scan => connections.scan(),
            Request::Stop => return,
        }
    }
}

/// Listens to all devices that match, each by itself.
pub fn listen(
    requests: Sender<Request>,
    received: &Receiver<Request>,
    device: &Matcher,
    on_message: OnSync,
    on_problem: &dyn Fn(String),
) {
    let hub = hub();
    let client = match &hub.client {
        Ok(client) => client,
        Err(status) => return on_problem(format!("MIDI is not available (error {status})")),
    };
    hub.listeners.lock().unwrap().push(requests);
    let device = Device {
        name: String::new(),
        matcher: device.clone(),
    };
    let mut ports: Vec<(u32, InputPort)> = Vec::new();
    loop {
        let sources = wanted(Sources.into_iter(), &device);
        ports.retain(|(id, _)| sources.iter().any(|(other, _)| other == id));
        for (id, source) in sources {
            if ports.iter().any(|(other, _)| *other == id) {
                continue;
            }
            let on_message = on_message.clone();
            let mut parser = Parser::for_sync();
            let port = client.input_port("Iridian sync", move |packets| {
                for packet in packets.iter() {
                    let at = instant(packet.timestamp());
                    parser.parse(packet.data(), |message| on_message(id, at, message));
                }
            });
            let connected = port.and_then(|port| port.connect_source(&source).map(|()| port));
            match connected {
                Ok(port) => ports.push((id, port)),
                Err(status) => on_problem(format!("error {status}")),
            }
        }
        match received.recv() {
            Ok(Request::Stop) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut Timebase) -> i32;
}

/// When something was, by the system's clock. 0 is now.
fn instant(timestamp: u64) -> Instant {
    static TIMEBASE: OnceLock<Timebase> = OnceLock::new();
    let timebase = TIMEBASE.get_or_init(|| {
        let mut timebase = Timebase::default();
        // Safety: it only fills this in.
        unsafe { mach_timebase_info(&mut timebase) };
        timebase
    });
    let now = Instant::now();
    if timestamp == 0 || timebase.denom == 0 {
        return now;
    }
    // Safety: it only reads the clock.
    let ticks = unsafe { mach_absolute_time() };
    let nanos = |ticks: u64| {
        let nanos = u128::from(ticks) * u128::from(timebase.numer) / u128::from(timebase.denom);
        // More than that is a mistake.
        Duration::from_nanos(nanos.min(1_000_000_000) as u64)
    };
    match ticks.checked_sub(timestamp) {
        Some(ago) => now.checked_sub(nanos(ago)).unwrap_or(now),
        None => now + nanos(timestamp - ticks),
    }
}

struct Connections {
    client: &'static Client,
    output: OutputPort,
    on_event: OnEvent,
    devices: Vec<Connection>,
}

struct Connection {
    device: Device,
    /// Receives from all of its sources.
    input: Option<InputPort>,
    sources: Vec<(u32, Source)>,
    destinations: Vec<(u32, Destination)>,
    /// Whether anyone has been told that it is not there.
    missing: bool,
}

impl Connections {
    fn set_devices(&mut self, devices: Vec<Device>) {
        let mut before = std::mem::take(&mut self.devices);
        for device in devices {
            let same = |c: &Connection| {
                c.device.name == device.name && c.device.matcher.same(&device.matcher)
            };
            let connection = match before.iter().position(same) {
                Some(i) => before.swap_remove(i),
                None => Connection {
                    input: self.input(&device.name),
                    device,
                    sources: Vec::new(),
                    destinations: Vec::new(),
                    missing: false,
                },
            };
            self.devices.push(connection);
        }
        drop(before);
        self.scan();
    }

    /// Something to connect sources to.
    fn input(&self, device: &str) -> Option<InputPort> {
        let mut parser = Parser::default();
        let on_event = self.on_event.clone();
        let name = device.to_owned();
        let port = self.client.input_port(device, move |packets| {
            for packet in packets.iter() {
                parser.parse(packet.data(), |message| {
                    on_event(Event::Message {
                        device: name.clone(),
                        data: message.to_vec(),
                    });
                });
            }
        });
        port.map_err(|status| {
            let message = format!("MIDI from '{device}' cannot be received (error {status})");
            (self.on_event)(Event::Problem(message));
        })
        .ok()
    }

    /// Connects to devices that have come, and lets go of those that have gone.
    fn scan(&mut self) {
        for connection in &mut self.devices {
            let device = &connection.device;
            let sources = wanted(Sources.into_iter(), device);
            let destinations = wanted(Destinations.into_iter(), device);
            let same = ids(&sources) == ids(&connection.sources)
                && ids(&destinations) == ids(&connection.destinations);
            let name = device.name.clone();
            if same {
                let empty = sources.is_empty() && destinations.is_empty();
                if empty && !connection.missing {
                    connection.missing = true;
                    (self.on_event)(Event::Missing {
                        device: name,
                        available: available(),
                    });
                }
                continue;
            }
            if let Some(input) = &connection.input {
                for (id, source) in &connection.sources {
                    if !sources.iter().any(|(other, _)| other == id) {
                        let _ = input.disconnect_source(source);
                    }
                }
                for (id, source) in &sources {
                    if !connection.sources.iter().any(|(other, _)| other == id)
                        && let Err(status) = input.connect_source(source)
                    {
                        let message =
                            format!("MIDI from '{name}' cannot be received (error {status})");
                        (self.on_event)(Event::Problem(message));
                    }
                }
            }
            connection.sources = sources;
            connection.destinations = destinations;
            // That is news enough.
            connection.missing = true;
            let gone = connection.sources.is_empty() && connection.destinations.is_empty();
            (self.on_event)(match gone {
                true => Event::Disconnected { device: name },
                false => Event::Connected { device: name },
            });
        }
    }

    fn send(&self, device: &str, data: &[u8]) {
        let connection = self.devices.iter().find(|c| c.device.name == device);
        let Some(connection) = connection else { return };
        for (_, destination) in &connection.destinations {
            // If it fails, the device has just gone.
            let _ = self.output.send(destination, &PacketBuffer::new(0, data));
        }
    }
}

fn ids<T>(endpoints: &[(u32, T)]) -> Vec<u32> {
    endpoints.iter().map(|(id, _)| *id).collect()
}

/// The endpoints of a device, by their ids.
fn wanted<T: AsRef<Object>>(all: impl Iterator<Item = T>, device: &Device) -> Vec<(u32, T)> {
    let wanted = all.filter_map(|endpoint| {
        let object = endpoint.as_ref();
        let matches = names(object).any(|name| device.matcher.matches(&name));
        // Devices that were connected before are still listed.
        (matches && !is_offline(object)).then_some((object.unique_id()?, endpoint))
    });
    wanted.collect()
}

fn names(endpoint: &Object) -> impl Iterator<Item = String> {
    let model = endpoint.get_property(&Properties::model()).ok();
    [endpoint.display_name(), endpoint.name(), model]
        .into_iter()
        .flatten()
}

fn is_offline(endpoint: &Object) -> bool {
    endpoint
        .get_property(&Properties::offline())
        .unwrap_or(false)
}

/// The names of all devices.
fn available() -> Vec<String> {
    let names = |object: &Object| match is_offline(object) {
        true => None,
        false => object.display_name(),
    };
    let sources = Sources.into_iter().filter_map(|s| names(s.as_ref()));
    let destinations = Destinations.into_iter().filter_map(|d| names(d.as_ref()));
    let mut all: Vec<_> = sources.chain(destinations).collect();
    all.sort();
    all.dedup();
    all
}
