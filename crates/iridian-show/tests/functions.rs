//! Functions that set something in every frame, and what they must never do to the output.
//!
//! All on loopback, with a receiver that watches the packets.

use std::{
    fs,
    net::UdpSocket,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_script::LogLevel;
use iridian_show::{Log, ScriptState, Session, SessionOptions, offline};

/// Longer than any hiccup of a busy machine, and shorter than a function may take.
const LONGEST_GAP: Duration = Duration::from_millis(200);

struct Rig {
    dir: tempfile::TempDir,
    socket: UdpSocket,
    log: Arc<Log>,
}

impl Rig {
    fn new(code: &str) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let timeout = Duration::from_secs(2);
        socket.set_read_timeout(Some(timeout)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let output = format!(
            r#"{{ "type": "artnet", "universe": 1, "host": "127.0.0.1", "port": {port} }}"#
        );
        let manifest = format!(r#"{{ "name": "Test", "outputs": [{output}] }}"#);
        fs::write(dir.path().join("iridian.json"), manifest).unwrap();
        let log = Arc::default();
        let rig = Self { dir, socket, log };
        rig.save(code);
        // Otherwise, the system reports that they were created once the project is open, and the code
        // is loaded again in the middle of a test.
        std::thread::sleep(Duration::from_millis(500));
        rig
    }

    fn save(&self, code: &str) {
        fs::write(self.dir.path().join("src/main.ts"), full(code)).unwrap();
    }

    fn open(&self) -> Session {
        Session::open(self.dir.path(), self.log.clone()).unwrap()
    }

    /// The first three values of the next packet.
    fn next(&self) -> [u8; 3] {
        let mut buffer = [0; 1500];
        loop {
            let length = self.socket.recv(&mut buffer).expect("no packets");
            if length > 20 && buffer.starts_with(b"Art-Net\0\x00\x50") {
                return buffer[18..21].try_into().unwrap();
            }
        }
    }

    #[track_caller]
    fn wait(&self, what: &str, condition: impl Fn([u8; 3]) -> bool) {
        let start = Instant::now();
        while !condition(self.next()) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{what}: {:?}",
                self.errors()
            );
        }
    }

    /// Checks that packets keep coming for a time, and returns their values.
    #[track_caller]
    fn watch(&self, time: Duration) -> Vec<[u8; 3]> {
        let start = Instant::now();
        let mut last = start;
        let mut packets = Vec::new();
        while start.elapsed() < time {
            packets.push(self.next());
            assert!(
                last.elapsed() < LONGEST_GAP,
                "a gap of {:?}",
                last.elapsed()
            );
            last = Instant::now();
        }
        let rate = packets.len() as f64 / time.as_secs_f64();
        assert!(rate > 30.0, "only {rate} packets per second");
        packets
    }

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

/// `moving` is set by a function that works.
fn full(code: &str) -> String {
    format!(
        "import {{ fixture, group, universe }} from '@iridian-dmx/sdk'; import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'
const [moving, bad, marker] = [1, 2, 3].map((n) => fixture(Dimmer, {{ id: `f${{n}}`, universe: 1, address: n }}))
moving.dimmer.set(({{ time }}) => time % 1)
let n = 0
{code}"
    )
}

/// Does something bad after a while, and checks that it does not affect the output.
#[track_caller]
fn check(bad: &str, others_carry_on: bool, expected: &str) {
    let rig = Rig::new(&format!(
        "bad.dimmer.set(() => {{\n  if (++n > 40) {{ {bad} }}\n  return 0.5\n}})\nmarker.dimmer.set(0.2)"
    ));
    // Code that has stopped stays so.
    let options = SessionOptions {
        restart_after: Duration::MAX,
        ..Default::default()
    };
    let session = Session::open_with(rig.dir.path(), rig.log.clone(), options).unwrap();
    rig.wait("output", |values| values[1..] == [128, 51]);
    let state = match others_carry_on {
        true => ScriptState::Running,
        false => ScriptState::Stopped,
    };

    // Until it has happened, and well beyond. Some machines take longer to use up all memory.
    let unaffected = |time| {
        let packets = rig.watch(time);
        assert!(packets.iter().all(|values| values[1..] == [128, 51]));
    };
    unaffected(Duration::from_secs(4));
    let start = Instant::now();
    while session.script().state != state && start.elapsed() < Duration::from_secs(30) {
        unaffected(Duration::from_secs(1));
    }
    unaffected(Duration::from_secs(1));
    let late = rig.watch(Duration::from_secs(1));
    let moves = late.iter().any(|values| values[0] != late[0][0]);
    assert_eq!(moves, others_carry_on, "{:?}", rig.errors());
    let errors = rig.errors();
    if expected.is_empty() {
        assert_eq!(errors, [""; 0]);
    } else {
        assert!(errors.last().unwrap().contains(expected), "{errors:?}");
        // Not in every frame. What cannot be stopped is told about when that is tried, too.
        let most = 1 + usize::from(expected == "cannot be stopped");
        assert!(errors.len() <= most, "{errors:?}");
    }
    assert_eq!(session.script().state, state);

    // Code that does not load changes nothing.
    rig.save("throw new Error('broken')");
    let packets = rig.watch(Duration::from_secs(1));
    assert!(packets.iter().all(|values| values[1..] == [128, 51]));

    // Code that does works as if nothing had happened.
    rig.save("marker.dimmer.set(1)");
    rig.wait("new code", |values| values[1..] == [0, 255]);
    let packets = rig.watch(Duration::from_secs(1));
    assert!(packets.iter().any(|values| values[0] != packets[0][0]));
    assert_eq!(session.script().state, ScriptState::Running);

    let start = Instant::now();
    drop(session);
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_function_that_throws_keeps_its_value() {
    check(
        "throw new Error('oops')",
        true,
        "src/main.ts:6:25: Error: oops. This is in the function that sets the dimmer of 'f2'",
    );
}

#[test]
fn a_function_that_throws_nonsense_keeps_its_value() {
    check(
        "throw { get message() { throw 1 }, toString() { throw 2 } }",
        true,
        "src/main.ts:5:12: ",
    );
}

#[test]
fn a_function_that_returns_something_wrong_keeps_its_value() {
    check(
        "return 'full' as any",
        true,
        r#"src/main.ts:5:12: TypeError: The dimmer of fixture 'f2' must be a number, not "full""#,
    );
}

#[test]
fn a_function_that_returns_a_promise_keeps_its_value() {
    check(
        "return Promise.resolve(1) as any",
        true,
        "must be a number, not Promise",
    );
}

#[test]
fn a_function_that_hangs_is_stopped() {
    check(
        "for (;;) {}",
        true,
        "src/main.ts:5:12: The function that sets the dimmer of 'f2' took more than 250 ms",
    );
}

#[test]
fn a_function_that_hangs_and_catches_everything_is_stopped() {
    check(
        "for (;;) try { for (;;) {} } catch {} finally { for (;;) {} }",
        true,
        "took more than 250 ms",
    );
}

#[test]
fn a_function_that_keeps_replacing_itself_does_not_hang() {
    check(
        "const f = () => { bad.dimmer.set(0.5); bad.dimmer.set(f); return 0.5 }; return f()",
        true,
        "",
    );
}

#[test]
fn a_function_that_is_slow_does_not_delay_the_output() {
    check(
        "const end = Date.now() + 100; while (Date.now() < end) {}",
        true,
        "",
    );
}

#[test]
fn a_function_that_hangs_in_native_code_does_not_delay_the_output() {
    check(
        "/^(a+)+$/.test('a'.repeat(60) + 'b')",
        true,
        "took more than 250 ms",
    );
}

#[test]
fn promises_that_never_end_do_not_delay_the_output() {
    check(
        "const f = () => { void Promise.resolve().then(f) }; f()",
        false,
        "Code that runs after a promise took too long",
    );
}

#[test]
fn promises_that_fail_do_not_delay_the_output() {
    check(
        "if (n === 50) void Promise.reject(new Error('oops'))",
        true,
        "Error: oops",
    );
}

#[test]
fn running_out_of_memory_does_not_delay_the_output() {
    check(
        // Some in every frame, as it would take too long all at once.
        "((globalThis as any).all ??= []).push(new Array(1_000_000).fill(Math.random()))",
        false,
        "used more than 256 MB",
    );
}

#[test]
fn running_out_of_stack_does_not_delay_the_output() {
    check(
        "const f = (): number => f() + 1; f()",
        true,
        "Maximum call stack size exceeded",
    );
}

#[test]
fn functions_are_called_before_the_first_frame() {
    let rig = Rig::new("marker.dimmer.set(1)\nbad.dimmer.set(() => 1)");
    let session = rig.open();
    // Never just one of them.
    rig.wait("output", |values| {
        assert!(matches!(values[1..], [0, 0] | [255, 255]), "{values:?}");
        values[1] == 255
    });

    // If that fails, the version before carries on.
    rig.save("bad.dimmer.set(() => {\n  throw new Error('early')\n})");
    let packets = rig.watch(Duration::from_secs(2));
    assert!(packets.iter().all(|values| values[1..] == [255, 255]));
    assert!(packets.iter().any(|values| values[0] != packets[0][0]));
    assert_eq!(session.script().state, ScriptState::Failed);
    let errors = rig.errors();
    let early = |error: &String| error.starts_with("src/main.ts:6:9: Error: early");
    // Saving can be noticed twice.
    assert!(!errors.is_empty() && errors.iter().all(early), "{errors:?}");
}

#[test]
fn saving_does_not_reset_the_time() {
    let code = |marker| {
        format!(
            "bad.dimmer.set(({{ time }}) => Math.min(time / 10, 1))\nmarker.dimmer.set({marker})"
        )
    };
    let rig = Rig::new(&code(0.2));
    let _session = rig.open();
    rig.wait("output", |values| values[2] == 51);
    rig.watch(Duration::from_secs(2));
    let before = rig.next()[1];
    rig.save(&code(1.0));
    rig.wait("new code", |values| {
        assert!(values[1] >= before, "{values:?} after {before}");
        values[2] == 255
    });
}

#[test]
fn functions_can_be_replaced_and_read_what_is_sent() {
    let rig = Rig::new(
        "bad.dimmer.set(() => 0.5)
marker.dimmer.set(() => {
  if (n++ === 80) bad.dimmer.set(0.25)
  return bad.dimmer.output
})
universe(1).channel(1).set(() => 77)",
    );
    let _session = rig.open();
    // Raw values win.
    rig.wait("output", |values| values == [77, 128, 128]);
    rig.wait("a constant instead", |values| values == [77, 64, 64]);
    assert_eq!(rig.errors(), [""; 0]);
}

fn record(path: &Path) -> String {
    let recording = offline::record(path, Duration::from_millis(1000), |_| {}).unwrap();
    recording.to_string()
}

#[test]
fn recording_is_exact() {
    let rig = Rig::new(
        "bad.dimmer.set(({ index, count, fixture }) => fixture.id === 'f2' ? (index + count) / 2 : 0)",
    );
    let recording = record(rig.dir.path());
    assert_eq!(recording, record(rig.dir.path()));
    let lines: Vec<_> = recording.lines().collect();
    assert_eq!(lines[1], "0.000 s, universe 1: 2=128");
    // The value is for the time of the frame.
    assert!(
        lines[23].starts_with("0.500 s, universe 1: 1=128"),
        "{recording}"
    );
}

#[test]
fn a_function_that_cannot_be_stopped_does_not_delay_the_output() {
    check(
        "Array.prototype.indexOf.call({ length: 2 ** 53 - 1 }, 1)",
        false,
        "cannot be stopped",
    );
}

#[test]
fn a_function_for_a_group_is_stopped_and_reported_once() {
    for (bad, expected) in [
        ("for (;;) {}", "took more than 250 ms"),
        ("throw 1", "1. This is in"),
    ] {
        let rig = Rig::new(&format!(
            "group('both', [bad, marker]).dimmer.set(() => {{ if (++n > 80) {{ {bad} }} return 0.5 }})"
        ));
        let _session = rig.open();
        rig.wait("output", |values| values[1..] == [128, 128]);
        let packets = rig.watch(Duration::from_secs(4));
        assert!(packets.iter().all(|values| values[1..] == [128, 128]));
        assert_ne!(packets[packets.len() - 1][0], packets[packets.len() - 3][0]);
        let errors = rig.errors();
        assert!(
            errors.len() == 1 && errors[0].contains(expected),
            "{errors:?}"
        );
    }
}

/// Opens a project whose code is started again if it stops.
fn open_resilient(rig: &Rig) -> Session {
    let options = SessionOptions {
        restart_after: Duration::from_secs(1),
        ..Default::default()
    };
    Session::open_with(rig.dir.path(), rig.log.clone(), options).unwrap()
}

#[test]
fn code_that_stops_is_started_again() {
    // It uses up all memory every few seconds. This is as bad as it gets.
    let rig = Rig::new(
        "bad.dimmer.set(() => {
  if (++n > 80) ((globalThis as any).all ??= []).push(new Array(1_000_000).fill(Math.random()))
  return 0.5
})
marker.dimmer.set(0.2)",
    );
    let session = open_resilient(&rig);
    rig.wait("output", |values| values[1..] == [128, 51]);
    // The code on disk is broken, so that is not what is started.
    rig.save("throw new Error('broken')");
    let packets = rig.watch(Duration::from_secs(8));
    assert!(packets.iter().all(|values| values[1..] == [128, 51]));
    let log = rig.log.since(0);
    let restarts = log
        .iter()
        .filter(|r| r.message == "Starting the code that was running again");
    assert!(restarts.count() >= 2, "{log:?}");
    let late = rig.watch(Duration::from_secs(1));
    assert!(late.iter().any(|values| values[0] != late[0][0]));
    // What matters is still what is on disk.
    assert_eq!(session.script().state, ScriptState::Failed);

    rig.save("marker.dimmer.set(1)");
    rig.wait("new code", |values| values[1..] == [0, 255]);
    assert_eq!(session.script().state, ScriptState::Running);
}

#[test]
fn running_out_of_memory_that_v8_does_not_count_does_not_delay_the_output() {
    check(
        "const memory = ((globalThis as any).memory ??= new WebAssembly.Memory({ initial: 1, maximum: 60000 }))
         const start = memory.grow(250) * 65536; new Uint8Array(memory.buffer, start).fill(1)",
        false,
        "used far too much memory",
    );
}
