//! Opens small projects and checks what they output.

use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_core::UniverseId;
use iridian_script::LogLevel;
use iridian_show::{Log, ScriptState, Session};

struct Project {
    dir: tempfile::TempDir,
    log: Arc<Log>,
}

impl Project {
    fn new(main: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let project = Self {
            dir,
            log: Arc::default(),
        };
        project.write("iridian.json", r#"{ "name": "Test" }"#);
        project.save(main);
        // Otherwise, the system reports that they were created once the project is open, and the code
        // is loaded again in the middle of a test.
        std::thread::sleep(Duration::from_millis(500));
        project
    }

    fn write(&self, file: &str, content: &str) {
        fs::write(self.dir.path().join(file), content).unwrap();
    }

    fn save(&self, main: &str) {
        self.write("src/main.ts", &code(main));
    }

    fn open(&self) -> Session {
        Session::open(self.dir.path(), self.log.clone()).unwrap()
    }

    /// Errors, as they are shown.
    fn errors(&self) -> Vec<String> {
        let records = self.log.since(0).into_iter();
        let errors = records.filter(|r| r.level == LogLevel::Error);
        errors
            .map(|r| match r.location {
                Some(location) => format!("{location}: {}", r.message),
                None => r.message,
            })
            .collect()
    }
}

fn code(main: &str) -> String {
    let sdk = "import { defineFixture, fixture, universe } from '@iridian-dmx/sdk'";
    let fixtures = "import { Dimmer } from '@iridian-dmx/fixtures-generic'";
    format!("{sdk}; {fixtures}\n{main}")
}

/// The value of a channel of universe 1.
fn channel(session: &Session, number: usize) -> Option<u8> {
    let frame = session.frame();
    let universe = frame.universe(UniverseId::new(1).unwrap())?;
    Some(universe.slots[number - 1])
}

#[track_caller]
fn wait(what: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(session: &Session, state: ScriptState) {
    wait(&format!("{state:?}"), || session.script().state == state);
}

#[test]
fn a_project_is_loaded_and_output() {
    let project = Project::new("universe(1).channel(1).set(128)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(128));
    wait_for(&session, ScriptState::Running);
    assert!(session.script().load_time.is_some());
    assert_eq!(session.name(), "Test");
    assert_eq!(project.errors(), [""; 0]);
}

#[test]
fn saving_replaces_the_show() {
    let project = Project::new("universe(1).channel(1).set(1)\nuniverse(1).channel(2).set(2)");
    let session = project.open();
    wait("output", || channel(&session, 2) == Some(2));
    project.save("universe(1).channel(1).set(10)");
    wait("new output", || channel(&session, 1) == Some(10));
    assert_eq!(channel(&session, 2), Some(0));
}

#[test]
fn a_folder_that_is_not_a_project_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let error = Session::open(dir.path(), Arc::default()).err().unwrap();
    assert!(error.to_string().contains("iridian.json: not found"));
    let error = Session::open(&dir.path().join("nope"), Arc::default()).err();
    assert!(error.unwrap().to_string().contains("nope"));
}

#[test]
fn code_that_cannot_be_loaded_does_not_change_the_output() {
    let project = Project::new("universe(1).channel(1).set(128)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(128));
    for (broken, expected) in [
        ("const x = = 1", "src/main.ts:2:11: SyntaxError"),
        (
            "universe(1).channel(1).set(0)\nthrow new Error('oops')",
            "src/main.ts:3:7: Error: oops",
        ),
        (
            "universe(1).channel(1).set(0)\nawait Promise.reject(new Error('later'))",
            "src/main.ts:3:22: Error: later",
        ),
        ("import './nope'", "src/main.ts:2:8: Cannot find './nope'"),
        (
            "universe(1).channel(1).set('full' as any)",
            "src/main.ts:2:24: TypeError: A channel value must be a number",
        ),
    ] {
        let before = project.errors().len();
        project.save(broken);
        wait("an error", || project.errors().len() > before);
        wait_for(&session, ScriptState::Failed);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(channel(&session, 1), Some(128), "{broken}");
        let errors = project.errors();
        assert!(errors.last().unwrap().starts_with(expected), "{errors:?}");
    }

    // A broken manifest is no different.
    project.write("iridian.json", "{");
    wait("manifest error", || {
        project.errors().last().unwrap().starts_with("iridian.json")
    });
    assert_eq!(channel(&session, 1), Some(128));

    project.write("iridian.json", r#"{ "name": "Test" }"#);
    project.save("universe(1).channel(1).set(200)");
    wait("recovery", || channel(&session, 1) == Some(200));
    wait_for(&session, ScriptState::Running);
}

#[test]
fn a_project_that_is_broken_from_the_start_can_be_fixed() {
    let project = Project::new("throw new Error('oops')");
    let session = project.open();
    wait_for(&session, ScriptState::Failed);
    // Nothing is sent, rather than zeros, so the lights keep whatever look they have.
    assert!(session.frame().universes.is_empty());
    project.save("universe(1).channel(1).set(5)");
    wait("output", || channel(&session, 1) == Some(5));
}

#[test]
fn a_script_that_hangs_does_not_delay_the_output_or_the_next_reload() {
    let project = Project::new("universe(1).channel(1).set(128)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(128));
    for hang in [
        "for (;;) {}",
        "for (;;) console.log('spam')",
        "const hoard = []\nfor (;;) hoard.push(new Array(1000).fill({}))",
    ] {
        let before = session.engine_stats();
        project.save(&format!("universe(1).channel(1).set(0)\n{hang}"));
        std::thread::sleep(Duration::from_secs(1));
        let after = session.engine_stats();
        assert_eq!(channel(&session, 1), Some(128));
        let frames = after.frames - before.frames;
        // Less than 44, as the machines that run tests in CI are often overloaded.
        assert!(frames >= 30, "{frames} frames in a second");

        project.save("universe(1).channel(1).set(128)\nuniverse(1).channel(2).set(1)");
        let start = Instant::now();
        wait("reload", || channel(&session, 2) == Some(1));
        assert!(start.elapsed() < Duration::from_secs(1));
        project.save("universe(1).channel(1).set(128)");
        wait("reload", || channel(&session, 2) == Some(0));
    }
}

#[test]
fn held_changes_load_once_when_released() {
    let project = Project::new("universe(1).channel(1).set(1)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(1));
    wait_for(&session, ScriptState::Running);
    let settled = session.settled();
    session.hold_reloads();
    project.save("universe(1).channel(1).set(2)");
    // Long enough for the change to have been seen.
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(channel(&session, 1), Some(1));
    assert_eq!(session.settled(), settled);
    session.release_reloads(false);
    wait("output", || channel(&session, 1) == Some(2));
    wait("settled", || session.settled() > settled);
    // Without changes, only if asked.
    let settled = session.settled();
    session.hold_reloads();
    session.release_reloads(false);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(session.settled(), settled);
    project.save("universe(1).channel(1).set(3)\nnope(");
    std::thread::sleep(Duration::from_millis(600));
    let settled = session.settled();
    session.hold_reloads();
    session.release_reloads(true);
    wait("settled", || session.settled() > settled);
    assert_eq!(session.script().state, ScriptState::Failed);
    assert_eq!(channel(&session, 1), Some(2));
}

#[test]
fn saving_takes_effect_quickly() {
    let project = Project::new("universe(1).channel(1).set(0)");
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(0));
    std::thread::sleep(Duration::from_millis(500));
    let mut times = Vec::new();
    for value in 1..=5 {
        let start = Instant::now();
        project.save(&format!("universe(1).channel(1).set({value})"));
        wait("output", || channel(&session, 1) == Some(value));
        times.push(start.elapsed());
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("from save to output: {times:?}");
    times.sort();
    // The machines that run tests in CI are often overloaded.
    let limit = if std::env::var_os("CI").is_some() {
        1500
    } else {
        300
    };
    assert!(times[2] < Duration::from_millis(limit), "{times:?}");
}

#[test]
fn a_dimmer_is_output() {
    let project = Project::new(
        "const front = fixture(Dimmer, { id: 'front', universe: 1, address: 10 })
front.dimmer.set(0.5)",
    );
    let session = project.open();
    wait("output", || channel(&session, 10) == Some(128));
    assert_eq!(channel(&session, 9), Some(0));
    assert_eq!(channel(&session, 11), Some(0));

    project.save(
        "fixture(Dimmer, { id: 'a', universe: 1, address: 1 })
  fixture(Dimmer, { id: 'a', universe: 1, address: 2 })
fixture(Dimmer, { id: 'b', universe: 1, address: 1 })",
    );
    wait("errors", || project.errors().len() == 2);
    assert_eq!(
        project.errors(),
        [
            "src/main.ts:3:3: There is already a fixture with the id 'a', at src/main.ts:2:1",
            "src/main.ts:4:1: Fixture 'b' (channel 1) overlaps 'a' (channel 1) in universe 1, at src/main.ts:2:1",
        ]
    );
    assert_eq!(channel(&session, 10), Some(128));
}

#[test]
fn patches_are_checked() {
    const BIG: &str = "const Big = defineFixture({
  name: 'Big', manufacturer: 'Test', shape: 'other',
  modes: {
    a: Array.from({ length: 20 }, (_, i) => ({ name: `${i}`, ...(i === 0 && { attribute: 'dimmer' as const }) })),
    b: [{ name: 'x' }],
  },
})
";
    let project = Project::new(&format!(
        "{BIG}const big = fixture(Big, {{ id: 'big', patch: '1.101', mode: 'a' }})\nbig.dimmer.set(1)"
    ));
    let session = project.open();
    wait("output", || channel(&session, 101) == Some(255));
    for (line, expected) in [
        (
            "fixture(Big, { id: 'x', patch: '1.500', mode: 'a' })",
            "Fixture 'x' does not fit: its 20 channels would end at 519, past 512",
        ),
        (
            "fixture(Dimmer, { id: 'x', patch: '1.120' }); fixture(Big, { id: 'y', patch: '1.101', mode: 'a' })",
            "Fixture 'y' (channels 101–120) overlaps 'x' (channel 120) in universe 1, at src/main.ts:9:1",
        ),
        (
            "fixture(Big, { id: 'x', patch: '1.1', mode: 'c' as any })",
            "Error: Fixture 'x' has no mode 'c'. Big has: a, b",
        ),
        (
            "fixture(Big, { id: 'x', patch: '1.1' } as any)",
            "Error: Fixture 'x' needs a mode. Big has: a, b",
        ),
        (
            "fixture(Dimmer, { id: 'x', patch: '1.513' })",
            "Fixture 'x' has the address 513, but addresses go from 1 to 512",
        ),
        (
            "fixture(Dimmer, { id: 'x', patch: '0.1' })",
            "Fixture 'x' has the universe 0, but universes are numbered from 1",
        ),
        (
            "fixture(Dimmer, { id: 'x', patch: '1/1' as any })",
            r#"must be a universe and an address, such as '1.101', not "1/1""#,
        ),
        (
            "fixture(Dimmer, { id: 'x', patch: '1.1', address: 2 } as any)",
            "needs either a patch or a universe and an address, not both",
        ),
    ] {
        let before = project.errors().len();
        project.save(&format!("{BIG}{line}"));
        wait("an error", || project.errors().len() > before);
        let errors = project.errors();
        let error = errors.last().unwrap();
        assert!(error.starts_with("src/main.ts:9:"), "{error}");
        assert!(error.ends_with(expected), "{error}");
        assert_eq!(channel(&session, 101), Some(255));
    }
}

const HAZER: &str = "
const Hazer = defineFixture({
  name: 'Hazer',
  manufacturer: 'Test',
  shape: 'hazer',
  modes: { '3ch': [{ name: 'Level', attribute: 'dimmer' }, { name: 'Macro' }, { name: 'Fan', default: 9 }] },
})
const hazer = fixture(Hazer, { id: 'hazer', universe: 1, address: 100 })
";

#[test]
fn raw_channels_are_output() {
    let project = Project::new(&format!(
        "{HAZER}
hazer.dimmer.set(1)
hazer.raw('Macro').set(40)
hazer.raw(1).set(20)
universe(1).channel(200).set(255)"
    ));
    let session = project.open();
    wait("output", || channel(&session, 200) == Some(255));
    // The raw value wins over the dimmer, and the fan has its default.
    let values = [100, 101, 102].map(|n| channel(&session, n).unwrap());
    assert_eq!(values, [20, 40, 9]);
    assert_eq!(project.errors(), [""; 0]);
}

#[test]
fn raw_channels_must_exist() {
    for (code, expected) in [
        (
            "hazer.raw(4)",
            "RangeError: A channel of fixture 'hazer' must be a whole number from 1 to 3, not 4",
        ),
        (
            "hazer.raw('Nope' as any)",
            "Error: Fixture 'hazer' has no channel 'Nope', only 'Level', 'Macro', 'Fan'",
        ),
    ] {
        let project = Project::new(&format!("{HAZER}{code}"));
        let session = project.open();
        wait_for(&session, ScriptState::Failed);
        assert!(
            project.errors()[0].ends_with(expected),
            "{:?}",
            project.errors()
        );
    }
}

#[test]
fn a_mixed_rig_of_generic_fixtures_is_output() {
    let project = Project::new(
        "import { Hazer, ledBar, MovingSpot, MovingWash, RgbaPar, RgbPar, RgbwauvPar, RgbwPar, SmokeMachine } from '@iridian-dmx/fixtures-generic'
import { color } from '@iridian-dmx/sdk'
const par = fixture(RgbwPar, { id: 'par', patch: '1.1', mode: '5ch' })
par.dimmer.set(0.5)
par.color.set('#ff0000')
const wash = fixture(MovingWash, { id: 'wash', patch: '1.11' })
wash.pan.set(-270)
wash.dimmer.set(1)
wash.color.set('white')
wash.zoom.set(45)
wash.strobe.set(20)
const spot = fixture(MovingSpot, { id: 'spot', patch: '1.31' })
spot.dimmer.set(1)
spot.color.set('#f01010')
spot.gobo.set('Stars')
const bar = fixture(ledBar(4), { id: 'bar', patch: '1.51', mode: 'rgb' })
bar.dimmer.set(1)
bar.color.set('blue')
bar.cells[1].color.set('red')
bar.cells[2].dimmer.set(0.5)
const hazer = fixture(Hazer, { id: 'hazer', patch: '1.71', mode: '2ch' })
hazer.fog.set(0.2)
fixture(SmokeMachine, { id: 'smoke', patch: '1.73', mode: '1ch' }).fog.set(1)
const uv = fixture(RgbwauvPar, { id: 'uv', patch: '1.81', mode: '6ch' })
uv.dimmer.set(1)
uv.color.set(color('black').with({ uv: 1 }))
fixture(RgbPar, { id: 'dark', patch: '1.91', mode: '3ch' }).color.set('white')
const amber = fixture(RgbaPar, { id: 'amber', patch: '1.101', mode: '4ch' })
amber.dimmer.set(1)
amber.color.set('yellow')",
    );
    let session = project.open();
    wait("output", || channel(&session, 1) == Some(128));
    assert_eq!(project.errors(), [""; 0]);
    let at = |first, count| -> Vec<u8> {
        let channels = first..first + count;
        channels.map(|n| channel(&session, n).unwrap()).collect()
    };
    assert_eq!(at(1, 5), [128, 255, 0, 0, 0]);
    assert_eq!(at(11, 11), [0, 0, 128, 0, 255, 255, 0, 0, 0, 255, 255]);
    assert_eq!(at(31, 10), [128, 0, 128, 0, 14, 24, 227, 255, 128, 0]);
    assert_eq!(at(51, 12), [0, 0, 255, 255, 0, 0, 0, 0, 128, 0, 0, 255]);
    assert_eq!(at(71, 3), [51, 0, 255]);
    assert_eq!(at(81, 6), [0, 0, 0, 0, 0, 255]);
    assert_eq!(at(91, 3), [0, 0, 0]);
    assert_eq!(at(101, 4), [0, 153, 0, 255]);
}
