//! RDM in a project, with devices that are simulated. Not through Art-Net: its answers come to a port that is the same for
//! all tests.

use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_core::UniverseId;
use iridian_show::{
    Log, RdmInfo, Session,
    rdm::{
        Setting, Uid,
        simulator::{SimulatedLine, SimulatedPro},
    },
};

const SPOT: Uid = Uid::new(0x4144, 1);
const WASH: Uid = Uid::new(0x9144, 2);

#[track_caller]
fn wait(session: &Session, what: &str, done: impl Fn(&RdmInfo) -> bool) -> RdmInfo {
    let start = Instant::now();
    loop {
        let [info] = session.rdm().try_into().unwrap();
        if done(&info) {
            return info;
        }
        let late = start.elapsed() > Duration::from_secs(60);
        assert!(!late, "{what}: {info:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn devices_are_found_while_the_show_runs() {
    let line = SimulatedLine::default();
    line.add(SPOT, "Spot", 1, &[("Basic", 12)]);
    line.add(WASH, "Wash", 101, &[("Standard", 16)]);
    let pro = SimulatedPro::start(line.clone()).unwrap();
    let project = tempfile::tempdir().unwrap();
    let manifest = format!(
        r#"{{ "name": "Test", "outputs": [
            {{ "type": "enttec-pro", "universe": 1, "device": "{}" }},
            {{ "type": "sacn", "universe": 1, "host": "127.0.0.1", "port": 9 }}
        ] }}"#,
        pro.path()
    );
    fs::write(project.path().join("iridian.json"), manifest).unwrap();
    fs::create_dir(project.path().join("src")).unwrap();
    // Nothing is patched yet.
    fs::write(project.path().join("src/main.ts"), "export {}").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let session = Session::open(project.path(), Arc::<Log>::default()).unwrap();

    let info = wait(&session, "there is an output", |_| true);
    assert_eq!((&*info.output, info.enabled), ("Enttec Pro", true));
    assert!(!info.state.searching && !info.state.searched);
    session.search_rdm();
    let info = wait(&session, "they are found", |info| {
        info.state.searched && !info.state.searching
    });
    assert_eq!(info.state.error, None);
    let devices: Vec<_> = info
        .state
        .devices
        .iter()
        .map(|d| (d.uid, &*d.model))
        .collect();
    assert_eq!(devices, [(SPOT, "Spot"), (WASH, "Wash")]);

    let universe = UniverseId::new(1).unwrap();
    session
        .set_rdm(universe, WASH, Setting::Address(0))
        .unwrap_err();
    session
        .set_rdm(universe, WASH, Setting::Address(200))
        .unwrap();
    wait(&session, "the address changes", |info| {
        info.state.devices[1].info.unwrap().address == Some(200)
    });
    line.change(WASH, |device| assert_eq!(device.address, 200));
    line.change(SPOT, |device| device.label = "Left".into());
    session.read_rdm(universe, SPOT).unwrap();
    wait(&session, "the label is read", |info| {
        info.state.devices[0].label == "Left"
    });
}
