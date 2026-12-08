//! RDM with devices that are simulated: an Art-Net node on loopback, and an interface on a pseudo-terminal.

use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddrV4},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use iridian_core::{Frame, UniverseFrame, UniverseId};
use iridian_io_dmx::{
    Output, OutputState, Outputs,
    artnet::{ArtNet, ArtNetConfig, ArtNetOutput, ArtNetRdm, PortAddress},
    rdm::{
        Controller, Device, RdmError, RdmState, Uid,
        simulator::{SimulatedLine, SimulatedNode, SimulatedPro},
    },
    usb::{UsbKind, UsbOutput},
};

const SPOT: Uid = Uid::new(0x4144, 1);
const WASH: Uid = Uid::new(0x9144, 2);

fn universe(number: u32) -> UniverseId {
    UniverseId::new(number).unwrap()
}

fn line() -> SimulatedLine {
    let line = SimulatedLine::default();
    line.add(SPOT, "Spot", 1, &[("Basic", 12), ("Extended", 24)]);
    line.add(WASH, "Wash", 101, &[("Standard", 16)]);
    line
}

/// Sends frames, like the engine.
struct Engine {
    outputs: Arc<Outputs>,
    /// How many frames there have been.
    frames: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    fn start() -> Self {
        let outputs = Arc::new(Outputs::new());
        let frames = Arc::<AtomicUsize>::default();
        let stop = Arc::<AtomicBool>::default();
        let thread = std::thread::spawn({
            let (outputs, frames, stop) = (outputs.clone(), frames.clone(), stop.clone());
            move || {
                for number in 0.. {
                    if stop.load(Relaxed) {
                        return;
                    }
                    let mut slots = [0; 512];
                    slots[0] = number as u8;
                    outputs.publish(Arc::new(Frame {
                        number,
                        universes: vec![UniverseFrame {
                            id: universe(1),
                            slots: Arc::new(slots),
                            changed_in: number,
                        }],
                        ..Default::default()
                    }));
                    frames.fetch_add(1, Relaxed);
                    std::thread::sleep(Duration::from_millis(23));
                }
            }
        });
        Self {
            outputs,
            frames,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        let _ = self.thread.take().unwrap().join();
    }
}

#[track_caller]
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[track_caller]
fn search(rdm: &Controller) -> RdmState {
    rdm.search();
    wait("the search has not ended", || !rdm.state().searching);
    rdm.state()
}

fn uids(state: &RdmState) -> Vec<Uid> {
    state.devices.iter().map(|device| device.uid).collect()
}

#[track_caller]
fn device(state: &RdmState, uid: Uid) -> &Device {
    let mut devices = state.devices.iter();
    devices.find(|device| device.uid == uid).unwrap()
}

/// That devices have been found and say what they are.
#[track_caller]
fn check_devices(state: &RdmState, line: &SimulatedLine) {
    assert_eq!(state.error, None);
    assert_eq!(uids(state), [SPOT, WASH]);
    let spot = device(state, SPOT);
    assert_eq!(spot.problem, None);
    assert_eq!(
        (&*spot.manufacturer, &*spot.model, &*spot.software),
        ("Simulated", "Spot", "1.0")
    );
    let info = spot.info.unwrap();
    assert_eq!(
        (info.footprint, info.personality, info.address),
        (12, 1, Some(1))
    );
    let personalities = spot.personalities.iter();
    let personalities = personalities.map(|p| (p.number, &*p.name, p.footprint));
    let expected = [(1, "Basic", Some(12)), (2, "Extended", Some(24))];
    assert!(personalities.eq(expected));
    assert_eq!(device(state, WASH).info.unwrap().address, Some(101));
    for uid in [SPOT, WASH] {
        // Looking only reads.
        line.change(uid, |device| assert_eq!(device.changes, []));
    }
}

struct Net {
    line: SimulatedLine,
    rdm: Controller,
    output: Output,
    _node: SimulatedNode,
    engine: Engine,
}

fn artnet() -> Net {
    let line = line();
    let loopback = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let lines = BTreeMap::from([(0x123, line.clone())]);
    let node = SimulatedNode::start(loopback, lines).unwrap();
    let config = ArtNetConfig {
        target: node.address(),
        universes: vec![
            (universe(1), PortAddress::new(0x123).unwrap()),
            // The node does not have it.
            (universe(2), PortAddress::new(0x124).unwrap()),
        ],
        sync: false,
    };
    let engine = Engine::start();
    let network = ArtNet::open(0).unwrap();
    let transport = ArtNetRdm::new(&network, &config);
    let driver = ArtNetOutput::new(&network, config);
    let output = engine.outputs.start("test", true, driver).unwrap();
    let rdm = Controller::start("test", Box::new(transport), output.gate()).unwrap();
    Net {
        line,
        rdm,
        output,
        _node: node,
        engine,
    }
}

struct Usb {
    line: SimulatedLine,
    rdm: Controller,
    output: Output,
    _pro: SimulatedPro,
    engine: Engine,
}

fn usb(kind: UsbKind, line: SimulatedLine) -> Usb {
    let pro = SimulatedPro::start(line.clone()).unwrap();
    let driver = UsbOutput::new(kind, Some(pro.path().into()), vec![universe(1)]);
    let transport = driver.rdm().unwrap();
    let engine = Engine::start();
    let output = engine.outputs.start("test", true, driver).unwrap();
    let rdm = Controller::start("test", Box::new(transport), output.gate()).unwrap();
    Usb {
        line,
        rdm,
        output,
        _pro: pro,
        engine,
    }
}

/// The longest that a line had no new channels between two moments.
fn longest_gap(line: &SimulatedLine, from: Instant, to: Instant) -> Duration {
    let times = line.frames().into_iter().map(|(time, _)| time);
    let times: Vec<_> = times.filter(|time| (from..to).contains(time)).collect();
    assert!(times.len() > 10, "only {} frames", times.len());
    let gaps = times.windows(2).map(|pair| pair[1] - pair[0]);
    gaps.max().unwrap()
}

#[test]
fn devices_are_found_through_an_art_net_node() {
    let net = artnet();
    // Nothing is sent unless it is told to.
    std::thread::sleep(Duration::from_millis(300));
    net.line.change(SPOT, |device| assert_eq!(device.asked, 0));
    assert_eq!(net.rdm.state(), RdmState::default());
    check_devices(&search(&net.rdm), &net.line);
    // One that is not there any more is not found again.
    net.line.change(WASH, |device| device.faults.gone = true);
    assert_eq!(uids(&search(&net.rdm)), [SPOT]);
}

#[test]
fn devices_are_found_through_a_usb_interface() {
    for kind in [UsbKind::EnttecPro, UsbKind::Dmxking] {
        let usb = usb(kind, line());
        check_devices(&search(&usb.rdm), &usb.line);
        usb.line.change(WASH, |device| device.faults.gone = true);
        assert_eq!(uids(&search(&usb.rdm)), [SPOT]);
        assert_eq!(usb.output.status().state, OutputState::Connected);
        assert_eq!(usb.output.status().errors, 0);
    }
}

#[test]
fn channels_keep_being_sent_meanwhile() {
    let usb = usb(UsbKind::EnttecPro, line());
    wait("no frames", || usb.line.frames().len() > 5);
    // So late that they count as not answering.
    for uid in [SPOT, WASH] {
        usb.line
            .change(uid, |device| device.faults.late = Duration::from_millis(60));
    }
    let (start, before) = (Instant::now(), usb.engine.frames.load(Relaxed));
    let state = search(&usb.rdm);
    let (took, made) = (start.elapsed(), usb.engine.frames.load(Relaxed) - before);
    assert_eq!(state.error, None);
    let frames = usb.line.frames();
    let frames = frames.iter().filter(|(time, _)| *time >= start).count();
    // A machine that is busy does not even make as many as it should.
    assert!(frames * 3 > made, "only {frames} of {made} frames");
    let gap = longest_gap(&usb.line, start, start + took);
    assert!(gap < took / 2, "nothing for {gap:?} of {took:?}");
    assert_eq!(usb.output.status().errors, 0);
}

#[test]
fn art_net_channels_do_not_wait_for_devices() {
    let net = artnet();
    wait("no frames", || net.line.frames().len() > 5);
    net.line.change(SPOT, |device| device.faults.deaf = true);
    let (start, before) = (Instant::now(), net.engine.frames.load(Relaxed));
    let state = search(&net.rdm);
    assert_eq!(device(&state, SPOT).problem, Some(RdmError::NoAnswer));
    let (end, made) = (Instant::now(), net.engine.frames.load(Relaxed) - before);
    let frames = net.line.frames();
    let frames = frames
        .iter()
        .filter(|(time, _)| (start..end).contains(time));
    let frames = frames.count();
    assert!(frames * 2 > made, "only {frames} of {made} frames");
    assert_eq!(net.output.status().errors, 0);
}

#[test]
fn devices_can_be_difficult() {
    let net = artnet();
    // It damages some, needs more time, and has long answers.
    net.line.change(SPOT, |device| {
        device.faults.damaged = 2;
        device.faults.busy = 3;
        device.faults.short = Some(4);
        device.faults.late = Duration::from_millis(30);
    });
    check_devices(&search(&net.rdm), &net.line);
    // Some get lost.
    net.line.change(SPOT, |device| device.faults.short = None);
    net.line.lose_every(7);
    check_devices(&search(&net.rdm), &net.line);
}

#[test]
fn devices_need_not_know_everything() {
    let net = artnet();
    // Supported parameters, its label, and whether it identifies itself.
    net.line.change(SPOT, |device| {
        device.faults.refuses = vec![0x50, 0x82, 0x1000]
    });
    let state = search(&net.rdm);
    let spot = device(&state, SPOT);
    assert_eq!((spot.problem.as_ref(), &*spot.model), (None, "Spot"));
}

#[test]
fn a_device_that_does_not_answer_holds_up_no_other() {
    for late in [None, Some(Duration::from_secs(1))] {
        let net = artnet();
        net.line.change(SPOT, |device| match late {
            // Its node still knows it.
            None => device.faults.deaf = true,
            // Its answers come when the next one is expected.
            Some(late) => device.faults.late = late,
        });
        let state = search(&net.rdm);
        assert_eq!(uids(&state), [SPOT, WASH]);
        assert_eq!(device(&state, SPOT).problem, Some(RdmError::NoAnswer));
        assert_eq!(device(&state, SPOT).info, None);
        assert_eq!(device(&state, WASH).problem, None);
    }
}

#[test]
fn a_device_can_disappear_while_it_is_asked() {
    let usb = usb(UsbKind::EnttecPro, line());
    let line = usb.line.clone();
    usb.rdm.search();
    wait("it is never asked", || {
        line.change(SPOT, |device| device.asked > 2)
    });
    line.change(SPOT, |device| device.faults.gone = true);
    wait("the search has not ended", || !usb.rdm.state().searching);
    let state = usb.rdm.state();
    assert_eq!(state.error, None);
    let spot = state.devices.iter().find(|device| device.uid == SPOT);
    // Depending on when it was.
    assert!(spot.is_none_or(|spot| spot.problem == Some(RdmError::NoAnswer)));
    assert_eq!(device(&state, WASH).problem, None);
}

#[test]
fn nothing_is_sent_while_the_output_is_off() {
    let net = artnet();
    net.output.set_enabled(false);
    let state = search(&net.rdm);
    assert_eq!(state.error.as_deref(), Some("the output is off"));
    net.output.set_enabled(true);
    net.engine.outputs.set_enabled(false);
    let state = search(&net.rdm);
    assert_eq!(state.error.as_deref(), Some("the output is off"));
    net.line.change(SPOT, |device| assert_eq!(device.asked, 0));
}

#[test]
fn an_interface_that_is_not_there_is_reported() {
    let path = Some("/dev/ttys-nothing".into());
    let driver = UsbOutput::new(UsbKind::EnttecPro, path, vec![universe(1)]);
    let transport = driver.rdm().unwrap();
    let engine = Engine::start();
    let output = engine.outputs.start("test", true, driver).unwrap();
    let rdm = Controller::start("test", Box::new(transport), output.gate()).unwrap();
    let error = search(&rdm).error.unwrap();
    assert!(error.contains("/dev/ttys-nothing"), "{error}");
}

#[test]
fn stopping_does_not_wait_for_devices() {
    let Usb {
        line,
        rdm,
        output,
        engine,
        _pro,
    } = usb(UsbKind::EnttecPro, line());
    rdm.search();
    wait("it is never asked", || {
        line.change(SPOT, |device| device.asked > 0)
    });
    let start = Instant::now();
    drop(rdm);
    drop(output);
    drop(engine);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn only_some_interfaces_can_do_it() {
    let can = |kind| {
        UsbOutput::new(kind, None, vec![universe(1)])
            .rdm()
            .is_some()
    };
    assert!(can(UsbKind::EnttecPro) && can(UsbKind::Dmxking));
    assert!(!can(UsbKind::Eurolite) && !can(UsbKind::OpenDmx) && !can(UsbKind::Udmx));
}
