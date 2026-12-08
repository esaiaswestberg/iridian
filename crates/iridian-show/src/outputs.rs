//! The outputs that a manifest asks for.

use std::{
    io, mem,
    net::{IpAddr, Ipv4Addr, SocketAddrV4},
    path::Path,
    sync::Arc,
};

use iridian_core::UniverseId;
use iridian_io_dmx::{
    Output, OutputStatus, Outputs,
    artnet::{self, ArtNet, ArtNetConfig, ArtNetOutput, ArtNetRdm, PortAddress},
    rdm::{Controller, RdmState, Setting, Uid},
    sacn::{self, Announcer, SacnConfig, SacnOutput, SacnTarget},
    usb::{UsbKind, UsbOutput},
};
use iridian_project::{Manifest, OutputConfig, sacn_cid};
use iridian_script::LogLevel;
use serde_json::Value;
use uuid::Uuid;

use crate::Log;

/// An output of the manifest, and how it is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputInfo {
    pub config: OutputConfig,
    /// As it is written in the manifest.
    pub json: Value,
    /// A name for showing to the user.
    pub name: String,
    /// Where it sends to, such as `2.0.0.10`.
    pub destination: String,
    pub enabled: bool,
    /// Or why it could not be started.
    pub status: Result<OutputStatus, String>,
}

/// The RDM devices that an output reaches.
#[derive(Clone, Debug, PartialEq)]
pub struct RdmInfo {
    /// The name of the output.
    pub output: String,
    pub enabled: bool,
    /// Those that it can have devices on.
    pub universes: Vec<u32>,
    pub state: RdmState,
}

struct Running {
    /// Whether it is enabled can differ from the manifest.
    config: OutputConfig,
    /// Whether the manifest says that it is enabled.
    enabled_in_manifest: bool,
    source_name: String,
    /// Dropped first, as it is of no use without the output.
    rdm: Option<Controller>,
    output: Result<Output, String>,
}

impl Running {
    /// Whether this is what an output with the given configuration would be.
    fn matches(&self, config: &OutputConfig, source_name: &str) -> bool {
        self.has_config(config)
            // Only sACN has a name of its own.
            && (self.source_name == source_name || !matches!(config, OutputConfig::Sacn(_)))
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.config = self.config.clone().with_enabled(enabled);
        if let Ok(output) = &self.output {
            output.set_enabled(enabled);
        }
    }

    /// Whether it has the given configuration, apart from being enabled.
    fn has_config(&self, config: &OutputConfig) -> bool {
        self.config.clone().with_enabled(true) == config.clone().with_enabled(true)
    }
}

/// Keeps outputs running that match the manifest.
pub struct OutputManager {
    outputs: Arc<Outputs>,
    /// In the order of the manifest.
    running: Vec<Running>,
    artnet: Option<Arc<ArtNet>>,
    cid: Option<Uuid>,
    /// Started with the first sACN output.
    announcer: Option<Announcer>,
    /// For each of `running`.
    json: Vec<Value>,
    /// Whether the outputs come from this machine's overrides.
    pub overridden: bool,
}

impl OutputManager {
    pub fn new(outputs: Arc<Outputs>) -> Self {
        Self {
            outputs,
            running: Vec::new(),
            artnet: None,
            cid: None,
            announcer: None,
            json: Vec::new(),
            overridden: false,
        }
    }

    /// Starts and stops outputs to match the manifest. Those that stay the same are not interrupted.
    pub fn apply(&mut self, manifest: &Manifest, project: &Path, log: &Log) {
        self.json = manifest.outputs_json.clone();
        self.overridden = manifest.outputs_overridden;
        let mut old: Vec<_> = std::mem::take(&mut self.running)
            .into_iter()
            .enumerate()
            .collect();
        let mut keep: Vec<Option<Running>> = manifest
            .outputs
            .iter()
            .map(|config| {
                let i = old
                    .iter()
                    .position(|(_, o)| o.output.is_ok() && o.matches(config, &manifest.name))?;
                Some(old.remove(i).1)
            })
            .collect();
        // What has changed stays disabled. If in doubt, it is safer not to send.
        let disabled: Vec<bool> = manifest
            .outputs
            .iter()
            .enumerate()
            .map(|(i, config)| {
                let same_place = |(place, o): &&(usize, Running)| {
                    *place == i && mem::discriminant(&o.config) == mem::discriminant(config)
                };
                old.iter()
                    .find(|(_, o)| o.has_config(config))
                    .or_else(|| old.iter().find(same_place))
                    .is_some_and(|(_, o)| {
                        !o.config.enabled() && o.enabled_in_manifest == config.enabled()
                    })
            })
            .collect();
        // The rest stop before any new ones start, so that two never send the same thing.
        drop(old);

        for ((config, kept), disabled) in manifest.outputs.iter().zip(&mut keep).zip(disabled) {
            let enabled_in_manifest = config.enabled();
            let running = match kept.take() {
                Some(mut kept) => {
                    if kept.enabled_in_manifest != enabled_in_manifest {
                        kept.set_enabled(enabled_in_manifest);
                        kept.enabled_in_manifest = enabled_in_manifest;
                    }
                    kept
                }
                None => {
                    let config = config
                        .clone()
                        .with_enabled(enabled_in_manifest && !disabled);
                    let started = self.start(&config, manifest, project, log);
                    let (output, rdm) = match started {
                        Ok((output, rdm)) => (Ok(output), rdm),
                        Err(error) => {
                            let name = display_name(&config);
                            log.write(LogLevel::Error, format!("Output {name}: {error}"));
                            (Err(error), None)
                        }
                    };
                    Running {
                        config,
                        enabled_in_manifest,
                        source_name: manifest.name.clone(),
                        rdm,
                        output,
                    }
                }
            };
            self.running.push(running);
        }
    }

    fn start(
        &mut self,
        config: &OutputConfig,
        manifest: &Manifest,
        project: &Path,
        log: &Log,
    ) -> Result<(Output, Option<Controller>), String> {
        let name = display_name(config);
        let outputs = self.outputs.clone();
        let with_rdm = |output: Output, transport| {
            let rdm = Controller::start(&name, transport, output.gate())?;
            Ok((output, Some(rdm)))
        };
        let universe = |id: u32| UniverseId::new(id).map_err(|e| e.to_string());
        let output = match config {
            OutputConfig::Artnet(c) => {
                let mapping = c.mapping().into_iter().map(|(id, address)| {
                    let address = u16::try_from(address).ok().and_then(PortAddress::new);
                    let address = address.ok_or("the Art-Net universe is too high")?;
                    Ok((universe(id)?, address))
                });
                let universes = mapping.collect::<Result<_, String>>()?;
                let target = match (c.host, &c.interface) {
                    (Some(host), _) => host,
                    (None, Some(interface)) => find_interface(interface)?
                        .broadcast
                        .ok_or(format!("{interface} cannot broadcast"))?,
                    (None, None) => Ipv4Addr::BROADCAST,
                };
                let network = self.artnet().map_err(|e| e.to_string())?;
                let config = ArtNetConfig {
                    target: SocketAddrV4::new(target, c.port.unwrap_or(artnet::PORT)),
                    universes,
                    sync: c.sync,
                };
                let transport = ArtNetRdm::new(&network, &config);
                let driver = ArtNetOutput::new(&network, config);
                let output = outputs.start(&name, c.enabled, driver);
                output.and_then(|output| with_rdm(output, Box::new(transport)))
            }
            OutputConfig::Sacn(c) => {
                let cid = *self.cid.get_or_insert_with(|| {
                    let (cid, saved) = sacn_cid(project);
                    if let Err(e) = saved {
                        let message = format!("The sACN id could not be saved: {e}");
                        log.write(LogLevel::Warn, message);
                    }
                    cid
                });
                let universes = config.universes().into_iter().map(universe);
                let target = match (c.host, &c.interface) {
                    (Some(host), _) => SacnTarget::Unicast(host),
                    (None, interface) => {
                        let interface = interface.as_deref().map(find_interface).transpose()?;
                        let interface = interface.map(|i| i.ip);
                        SacnTarget::Multicast { interface }
                    }
                };
                let config = SacnConfig {
                    target,
                    port: c.port.unwrap_or(sacn::PORT),
                    universes: universes.collect::<Result<_, _>>()?,
                    priority: c.priority,
                    source_name: c.source_name.clone().unwrap_or(manifest.name.clone()),
                    cid,
                    sync_universe: c.sync_universe,
                };
                let driver = SacnOutput::new(config).map_err(|e| e.to_string())?;
                match self.announcer() {
                    Ok(announcer) => announcer.add(&driver),
                    // Receivers can do without.
                    Err(e) => {
                        let message = format!("sACN universes cannot be announced: {e}");
                        log.write(LogLevel::Warn, message);
                    }
                }
                let output = outputs.start(&name, c.enabled, driver);
                output.map(|output| (output, None))
            }
            OutputConfig::EnttecPro(c)
            | OutputConfig::Dmxking(c)
            | OutputConfig::Eurolite(c)
            | OutputConfig::OpenDmx(c)
            | OutputConfig::Udmx(c) => {
                let kind = match config {
                    OutputConfig::Dmxking(_) => UsbKind::Dmxking,
                    OutputConfig::Eurolite(_) => UsbKind::Eurolite,
                    OutputConfig::OpenDmx(_) => UsbKind::OpenDmx,
                    OutputConfig::Udmx(_) => UsbKind::Udmx,
                    _ => UsbKind::EnttecPro,
                };
                let universes = config.universes().into_iter().map(universe);
                let universes = universes.collect::<Result<Vec<_>, _>>()?;
                let max = kind.max_universes();
                if universes.len() > max {
                    let plural = if max == 1 { "" } else { "s" };
                    return Err(format!(
                        "this type of output has {max} universe{plural} at most"
                    ));
                }
                let device = c.device.clone().filter(|d| d != "auto");
                let driver = UsbOutput::new(kind, device, universes);
                let transport = driver.rdm();
                let output = outputs.start(&name, c.enabled, driver);
                output.and_then(|output| match transport {
                    Some(transport) => with_rdm(output, Box::new(transport)),
                    None => Ok((output, None)),
                })
            }
        };
        output.map_err(|e| e.to_string())
    }

    /// Enables or disables an output, until what the manifest says about that changes. Nothing happens if it is not
    /// the one that the caller thinks, according to how it is written in the manifest.
    pub fn set_enabled(&mut self, index: usize, json: &Value, enabled: bool) {
        if self.json.get(index) == Some(json)
            && let Some(running) = self.running.get_mut(index)
        {
            running.set_enabled(enabled);
        }
    }

    /// Whether any output may send.
    pub fn all_enabled(&self) -> bool {
        self.outputs.enabled()
    }

    pub fn set_all_enabled(&self, enabled: bool) {
        self.outputs.set_enabled(enabled);
    }

    pub fn info(&self) -> Vec<OutputInfo> {
        let outputs = self
            .running
            .iter()
            .zip(&self.json)
            .map(|(running, json)| OutputInfo {
                json: json.clone(),
                name: display_name(&running.config),
                destination: destination(&running.config),
                enabled: running.config.enabled(),
                status: match &running.output {
                    Ok(output) => Ok(output.status()),
                    Err(error) => Err(error.clone()),
                },
                config: running.config.clone(),
            });
        outputs.collect()
    }

    /// The RDM devices of each output that can have some.
    pub fn rdm(&self) -> Vec<RdmInfo> {
        let infos = self.running.iter().filter_map(|running| {
            let mut universes = running.config.universes();
            if !matches!(running.config, OutputConfig::Artnet(_)) {
                // Only the first port of USB interfaces has RDM.
                universes.truncate(1);
            }
            Some(RdmInfo {
                universes,
                output: display_name(&running.config),
                enabled: running.config.enabled(),
                state: running.rdm.as_ref()?.state(),
            })
        });
        infos.collect()
    }

    /// Looks for RDM devices on all outputs that are enabled.
    pub fn search_rdm(&self) {
        for running in &self.running {
            if let Some(rdm) = &running.rdm
                && running.config.enabled()
            {
                rdm.search();
            }
        }
    }

    /// Changes something on an RDM device, or just asks it about itself again.
    pub fn tell_rdm(
        &self,
        universe: UniverseId,
        uid: Uid,
        setting: Option<Setting>,
    ) -> Result<(), String> {
        let mut controllers = self.running.iter().filter_map(|running| {
            let rdm = running.rdm.as_ref().filter(|_| running.config.enabled())?;
            let devices = rdm.state().devices;
            let has = devices
                .iter()
                .any(|d| d.uid == uid && d.universe == universe);
            has.then_some(rdm)
        });
        let rdm = controllers.next();
        let rdm = rdm.ok_or("This device is not there any more, or its output is off")?;
        match setting {
            Some(setting) => rdm.set(universe, uid, setting),
            None => rdm.read(universe, uid),
        }
    }

    fn announcer(&mut self) -> io::Result<&Announcer> {
        match &mut self.announcer {
            Some(announcer) => Ok(announcer),
            none => Ok(none.insert(Announcer::start()?)),
        }
    }

    /// The app's connection to Art-Net.
    pub fn artnet(&mut self) -> io::Result<Arc<ArtNet>> {
        match &self.artnet {
            Some(network) => Ok(network.clone()),
            None => Ok(self.artnet.insert(ArtNet::open(artnet::PORT)?).clone()),
        }
    }

    /// The Art-Net nodes that have been found.
    pub fn artnet_nodes(&self) -> Vec<artnet::Node> {
        self.artnet
            .as_ref()
            .map_or(vec![], |network| network.nodes())
    }
}

fn display_name(config: &OutputConfig) -> String {
    if let Some(name) = config.name() {
        return name.into();
    }
    let kind = match config {
        OutputConfig::Artnet(_) => "Art-Net",
        OutputConfig::Sacn(_) => "sACN",
        OutputConfig::EnttecPro(_) => "Enttec Pro",
        OutputConfig::OpenDmx(_) => "Open DMX",
        OutputConfig::Dmxking(_) => "DMXking",
        OutputConfig::Udmx(_) => "uDMX",
        OutputConfig::Eurolite(_) => "Eurolite",
    };
    kind.into()
}

fn destination(config: &OutputConfig) -> String {
    let (host, interface, all) = match config {
        OutputConfig::Artnet(c) => (c.host, &c.interface, "broadcast"),
        OutputConfig::Sacn(c) => (c.host, &c.interface, "multicast"),
        OutputConfig::EnttecPro(c)
        | OutputConfig::OpenDmx(c)
        | OutputConfig::Dmxking(c)
        | OutputConfig::Udmx(c)
        | OutputConfig::Eurolite(c) => return c.device.clone().unwrap_or("auto".into()),
    };
    match (host, interface) {
        (Some(host), _) => host.to_string(),
        (None, Some(interface)) => format!("{all} on {interface}"),
        (None, None) => all.into(),
    }
}

struct Interface {
    ip: Ipv4Addr,
    broadcast: Option<Ipv4Addr>,
}

/// Finds a network interface by name or address.
fn find_interface(wanted: &str) -> Result<Interface, String> {
    let interfaces = if_addrs::get_if_addrs().map_err(|e| e.to_string())?;
    let found = interfaces
        .iter()
        .find_map(|interface| match &interface.addr {
            if_addrs::IfAddr::V4(addr) => {
                let matches = interface.name == wanted || IpAddr::V4(addr.ip).to_string() == wanted;
                matches.then_some(Interface {
                    ip: addr.ip,
                    broadcast: addr.broadcast,
                })
            }
            if_addrs::IfAddr::V6(_) => None,
        });
    found.ok_or_else(|| format!("there is no network interface '{wanted}' with an IPv4 address"))
}
