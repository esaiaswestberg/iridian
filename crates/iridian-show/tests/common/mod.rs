//! A project that sends to loopback, and a receiver for that.

// Not all tests use all of it.
#![allow(dead_code)]

use std::{
    fs,
    net::UdpSocket,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_core::{
    ControlKey,
    control::{ControlInput, ControlValue},
};
use iridian_script::LogLevel;
use iridian_show::{Log, Session, SessionOptions, TypeChecker};

/// Longer than any hiccup of a busy machine, and shorter than a function may take.
const LONGEST_GAP: Duration = Duration::from_millis(200);

/// In seconds.
pub const STEP: f64 = 0.25;

/// How often `check_steps` can try on GitHub's runners.
pub const CI_TRIES: u32 = 5;

/// Sets the first value to something else in every step, for ten minutes.
pub const STEPS: &str =
    "const on = sdk.effect('On', { target: a, attributes: { dimmer: 1 }, layer: 'base' })
for (let i = 0; i < 4 * 600; i++) sdk.at(i / 4, () => i % 2 ? on.start() : on.stop())
";

pub struct Rig {
    pub dir: tempfile::TempDir,
    socket: UdpSocket,
    pub log: Arc<Log>,
}

impl Rig {
    pub fn new(code: &str) -> Self {
        Self::with_manifest(code, "")
    }

    /// `more` is added to the manifest.
    pub fn with_manifest(code: &str, more: &str) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let timeout = Duration::from_secs(10);
        socket.set_read_timeout(Some(timeout)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let log = Arc::default();
        let rig = Self { dir, socket, log };
        rig.save_manifest(more);
        rig.save(code);
        // Otherwise, the system reports that they were created once the project is open, and the code
        // is loaded again in the middle of a test.
        std::thread::sleep(Duration::from_millis(500));
        rig
    }

    pub fn save_manifest(&self, more: &str) {
        let port = self.socket.local_addr().unwrap().port();
        let output = format!(
            r#"{{ "type": "artnet", "universe": 1, "host": "127.0.0.1", "port": {port} }}"#
        );
        let manifest = format!(r#"{{ "name": "Test", "outputs": [{output}]{more} }}"#);
        fs::write(self.dir.path().join("iridian.json"), manifest).unwrap();
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The code starts in line 3.
    pub fn save(&self, code: &str) {
        let code = format!(
            "import * as sdk from '@iridian-dmx/sdk'; import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'; const {{ fixture, surface, signal, onChange }} = sdk
const [a, b, c] = [1, 2, 3].map((n) => fixture(Dimmer, {{ id: `f${{n}}`, universe: 1, address: n }})) as any[]
{code}"
        );
        self.save_file("src/main.ts", &code);
    }

    pub fn save_file(&self, file: &str, content: &str) {
        fs::write(self.dir.path().join(file), content).unwrap();
    }

    pub fn open(&self) -> Session {
        self.open_with(SessionOptions::default())
    }

    pub fn open_with(&self, options: SessionOptions) -> Session {
        Session::open_with(self.dir.path(), self.log.clone(), options).unwrap()
    }

    /// The first three values of the next packet.
    pub fn next(&self) -> [u8; 3] {
        let mut buffer = [0; 1500];
        let start = Instant::now();
        loop {
            // Others still come if there is no show.
            let late = start.elapsed() > Duration::from_secs(10);
            assert!(!late, "no packets: {:?}", self.errors());
            let length = self.socket.recv(&mut buffer).expect("no packets");
            if length > 20 && buffer.starts_with(b"Art-Net\0\x00\x50") {
                return buffer[18..21].try_into().unwrap();
            }
        }
    }

    #[track_caller]
    pub fn wait(&self, what: &str, condition: impl Fn([u8; 3]) -> bool) {
        let start = Instant::now();
        loop {
            let values = self.next();
            if condition(values) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{what}: {values:?}, {:?}",
                self.errors()
            );
        }
    }

    /// Checks that packets keep coming for a time, and returns their values.
    #[track_caller]
    pub fn watch(&self, time: Duration) -> Vec<[u8; 3]> {
        let start = Instant::now();
        let mut last = start;
        let mut packets = Vec::new();
        while start.elapsed() < time {
            packets.push(self.next());
            let gap = last.elapsed();
            assert!(gap < LONGEST_GAP, "a gap of {gap:?}");
            last = Instant::now();
        }
        packets
    }

    /// Forgets packets that have already come.
    pub fn drain(&self) {
        self.socket.set_nonblocking(true).unwrap();
        while self.socket.recv(&mut [0; 1500]).is_ok() {}
        self.socket.set_nonblocking(false).unwrap();
    }

    /// Checks that the first value changes whenever a position is a multiple of `STEP`, if the code is
    /// `STEPS` and follows something. `position` is where that is at some time. It may take a frame of
    /// timecode.
    #[track_caller]
    ///
    /// GitHub's runners can be held up for longer than a frame, so this tries again there.
    pub fn check_steps(&self, time: Duration, frame: f64, position: impl Fn(Instant) -> f64) {
        let (tries, frame) = match std::env::var_os("CI") {
            Some(_) => (CI_TRIES, 1.5 * frame),
            None => (1, frame),
        };
        let mut result = Ok(());
        for _ in 0..tries {
            result = self.try_steps(time, frame, &position);
            match &result {
                Ok(()) => break,
                Err(problem) => eprintln!("{problem}"),
            }
        }
        result.unwrap();
    }

    fn try_steps(
        &self,
        time: Duration,
        frame: f64,
        position: impl Fn(Instant) -> f64,
    ) -> Result<(), String> {
        self.drain();
        let start = Instant::now();
        let mut before = self.next()[0];
        let mut late = Vec::new();
        while start.elapsed() < time {
            let value = self.next()[0];
            if value != before {
                let position = position(Instant::now());
                late.push(position - (position / STEP).round() * STEP);
            }
            before = value;
        }
        let expected = (time.as_secs_f64() / STEP) as usize;
        if late.len() + 1 < expected {
            return Err(format!("only {} changes", late.len()));
        }
        // Those that are late only because this test does not get to run are rare.
        let off = late.iter().filter(|late| !(-0.005..frame).contains(*late));
        if off.count() * 10 > late.len() {
            return Err(format!("{frame}: {late:?}"));
        }
        late.sort_by(f64::total_cmp);
        eprintln!(
            "late by {:.1} to {:.1} ms, {:.1} ms usually",
            late[0] * 1000.0,
            late[late.len() - 1] * 1000.0,
            late[late.len() / 2] * 1000.0
        );
        Ok(())
    }

    pub fn messages(&self, level: LogLevel) -> Vec<String> {
        let records = self.log.since(0).into_iter();
        let records = records.filter(|r| r.level == level);
        records
            .map(|r| match r.location {
                Some(location) => format!("{location}: {}", r.message),
                None => r.message,
            })
            .collect()
    }

    pub fn errors(&self) -> Vec<String> {
        self.messages(LogLevel::Error)
    }

    /// Operates a control on the surface 'Main'.
    pub fn operate(&self, session: &Session, id: &str, input: ControlInput) {
        session.operate(&key(id), input);
    }

    pub fn set(&self, session: &Session, id: &str, value: ControlValue) {
        self.operate(session, id, ControlInput::Set { value });
    }

    pub fn press(&self, session: &Session, id: &str, pressed: bool) {
        self.operate(session, id, ControlInput::Press { pressed });
    }

    pub fn value(&self, session: &Session, id: &str) -> Option<ControlValue> {
        session.control(&key(id))
    }

    /// Waits for a control to have a value. Packets of before can still be waiting to be received.
    #[track_caller]
    pub fn wait_for(&self, session: &Session, id: &str, value: ControlValue) {
        let value = Some(value);
        let start = Instant::now();
        while self.value(session, id) != value {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{id}: {:?}, {:?}",
                self.value(session, id),
                self.errors()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // So that what is received next is up to date.
        self.drain();
    }
}

fn key(id: &str) -> ControlKey {
    ControlKey {
        surface: "Main".into(),
        id: id.into(),
    }
}

/// With type checks.
pub fn type_checked() -> SessionOptions {
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/resources");
    let checker = TypeChecker::find(&resources)
        .expect("the compiler is missing: run `pnpm install` and `pnpm -r build`");
    SessionOptions {
        type_checker: Some(checker),
        ..SessionOptions::default()
    }
}
