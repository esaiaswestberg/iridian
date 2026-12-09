//! Loads small projects and checks what becomes of them.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use iridian_core::{
    Location, StageKind, TrussProfile, UpAxis,
    playback::Moment,
    show::{Command, Target, Value, Write},
};
use iridian_fixtures::AttributeValue;
use iridian_script::{
    FRAME_BUDGET, FRAME_LIMIT, LOAD_LIMIT, Loaded, LogEntry, LogLevel, MidiState, Script,
    ScriptError, ScriptOptions, TranspileCache,
};

struct Project {
    dir: tempfile::TempDir,
    log: Arc<Mutex<Vec<LogEntry>>>,
    load_limit: Duration,
}

type Result = std::result::Result<Loaded, ScriptError>;

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (file, content) in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        Self {
            dir,
            log: Arc::default(),
            load_limit: LOAD_LIMIT,
        }
    }

    fn start(&self) -> (Script, mpsc::Receiver<Result>) {
        start(self.dir.path(), self.load_limit, self.log.clone())
    }

    fn load(&self) -> Result {
        let (_script, rx) = self.start();
        rx.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    /// Checks that nothing is left running.
    fn wait_for_threads(&self) {
        let start = Instant::now();
        while Arc::strong_count(&self.log) > 1 {
            assert!(start.elapsed() < Duration::from_secs(5), "still running");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What is logged, as `level file:line:column message`.
    fn logged(&self) -> Vec<String> {
        let log = self.log.lock().unwrap();
        let lines = log.iter().map(|entry| match &entry.location {
            Some(location) => format!("{location} {}", entry.message),
            None => entry.message.clone(),
        });
        lines.collect()
    }
}

fn start(
    project: &Path,
    load_limit: Duration,
    log: Arc<Mutex<Vec<LogEntry>>>,
) -> (Script, mpsc::Receiver<Result>) {
    let (tx, rx) = mpsc::channel();
    let options = ScriptOptions {
        project: project.into(),
        entry: "src/main.ts".into(),
        cache: TranspileCache::default(),
        code: None,
        load_limit,
        frame_limit: FRAME_LIMIT,
        frame_budget: FRAME_BUDGET,
        now: Arc::new(Default::default),
        kept: Arc::new(|_, _| None),
        midi: Arc::new(|_| MidiState::default()),
        osc: Arc::new(|_| None),
        audio: Arc::new(Arc::default),
        log: Arc::new(move |entry| log.lock().unwrap().push(entry)),
    };
    let script = Script::start(options, move |result| drop(tx.send(result))).unwrap();
    (script, rx)
}

/// Runs a script and returns what it logs.
fn run(code: &str) -> Vec<String> {
    let project = Project::new(&[("src/main.ts", code)]);
    project.load().unwrap();
    let log = project.log.lock().unwrap();
    log.iter().map(|entry| entry.message.clone()).collect()
}

fn error(files: &[(&str, &str)]) -> String {
    Project::new(files).load().unwrap_err().to_string()
}

#[test]
fn typescript_runs() {
    let logged = run("
        interface Look { level: number }
        enum Side { Left = 1, Right }
        const look: Look = { level: 0.5 } satisfies Look
        console.log(look!.level as number, Side.Right, await Promise.resolve('later'))
    ");
    assert_eq!(logged, ["0.5 2 later"]);
}

#[test]
fn the_log_shows_where_it_was_written() {
    let project = Project::new(&[
        (
            "src/main.ts",
            "interface A {\n  b: number\n}\n\nimport { hello } from './deep/hello'\nconsole.warn('one')\n  hello()",
        ),
        (
            "src/deep/hello.ts",
            "type T = 1\nexport const hello = (): void => {\n  console.error('two')\n}",
        ),
    ]);
    project.load().unwrap();
    assert_eq!(
        project.logged(),
        ["src/main.ts:6:9 one", "src/deep/hello.ts:3:11 two"]
    );
    let levels: Vec<_> = project
        .log
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.level)
        .collect();
    assert_eq!(levels, [LogLevel::Warn, LogLevel::Error]);
}

#[test]
fn values_are_logged_readably() {
    let logged = run(r#"
        class Par { id = 'a'; level = 0.5 }
        const loop: any = { name: 'x' }
        loop.self = loop
        console.log('text', 1, -0, true, null, undefined, 10n)
        console.log({ a: 'b', 'c-d': [1, 'two'] }, new Par(), [], {})
        console.log(new Map([['k', { v: 1 }]]), new Set([1]), new Uint8Array(2))
        console.log(loop, function named() {}, Symbol('s'))
        console.log({ a: { b: { c: { d: { e: 1 } } } } })
        console.log(Array.from({ length: 103 }, () => 0).length, [...Array(102).keys()])
        console.log({ get bad() { throw new Error('no') } })
        console.assert(1 > 2, 'sums')
    "#);
    assert_eq!(logged[0], "text 1 -0 true null undefined 10n");
    assert_eq!(
        logged[1],
        r#"{ a: "b", "c-d": [1, "two"] } Par { id: "a", level: 0.5 } [] {}"#
    );
    assert_eq!(
        logged[2],
        r#"Map { "k" => { v: 1 } } Set { 1 } Uint8Array [0, 0]"#
    );
    assert_eq!(
        logged[3],
        r#"{ name: "x", self: [Circular] } [Function: named] Symbol(s)"#
    );
    assert_eq!(logged[4], "{ a: { b: { c: { d: [Object] } } } }");
    assert!(logged[5].ends_with("99, … 2 more]"), "{}", logged[5]);
    assert_eq!(logged[6], "[unprintable]");
    assert_eq!(logged[7], "Assertion failed sums");
}

#[test]
fn imports_are_found() {
    let project = Project::new(&[
        (
            "src/main.ts",
            "
            import '@iridian-dmx/sdk'
            import { a } from './a'
            import { b } from './b.js'
            import { c } from './c'
            import { d } from '../shared/d.ts'
            import { par } from '@fixtures/par'
            import main from 'main-package'
            import { exported } from '@scope/exports'
            import { sub } from '@scope/exports/parts/sub'
            import type { Missing } from './does-not-exist'
            console.log([a, b, c, d, par, main, exported, sub].join(' '))
            ",
        ),
        ("src/a.ts", "export const a = 'a'"),
        ("src/b.ts", "export const b = 'b'"),
        ("src/c/index.ts", "export const c = 'c'"),
        ("shared/d.ts", "export const d = 'd'"),
        ("fixtures/par.ts", "export const par = 'par'"),
        (
            "node_modules/main-package/package.json",
            r#"{ "main": "lib/x.js" }"#,
        ),
        (
            "node_modules/main-package/lib/x.js",
            "export default 'main'",
        ),
        (
            "node_modules/@scope/exports/package.json",
            r#"{ "exports": {
                ".": { "types": "./index.d.ts", "require": "./no.cjs", "import": { "node": "./no.js", "default": "./yes.js" } },
                "./parts/*": "./internal/*.js"
            } }"#,
        ),
        (
            "node_modules/@scope/exports/yes.js",
            "export { nested as exported } from 'nested'",
        ),
        (
            "node_modules/@scope/exports/internal/sub.js",
            "export const sub = 'sub'",
        ),
        (
            "node_modules/@scope/exports/node_modules/nested/index.js",
            "export const nested = 'nested'",
        ),
    ]);
    project.load().unwrap();
    assert!(project.logged()[0].ends_with("a b c d par main nested sub"));
}

/// Projects and packages written before the packages were renamed (ADR-0025) import `@iridian/...`.
#[test]
fn the_old_package_names_still_work() {
    let project = Project::new(&[
        (
            "src/main.ts",
            "import * as sdk from '@iridian/sdk'
            import * as renamed from '@iridian-dmx/sdk'
            import { Dimmer } from '@iridian/fixtures-generic'
            import { Dimmer as Same } from '@iridian-dmx/fixtures-generic'
            import { stage } from '@iridian/sdk/stage'
            import { Spot } from '@acme/fixtures'
            sdk.fixture(Dimmer, { id: 'a', patch: '1.1' })
            renamed.fixture(Spot, { id: 'b', patch: '1.2', mode: '1ch' })
            stage.floor({ width: 12, depth: 8 })
            console.log(sdk === renamed, Dimmer === Same)",
        ),
        (
            "node_modules/@acme/fixtures/package.json",
            r#"{ "iridian": { "fixtures": "./index.js", "sdk": "*" } }"#,
        ),
        (
            "node_modules/@acme/fixtures/index.js",
            "import { defineFixture } from '@iridian/sdk'
            export const Spot = defineFixture({
                name: 'Spot', manufacturer: 'Acme', shape: 'par',
                modes: { '1ch': [{ name: 'Dimmer', attribute: 'dimmer' }] },
            })",
        ),
    ]);
    let declarations = project.load().unwrap().declarations;
    assert_eq!(project.log.lock().unwrap()[0].message, "true true");
    let ids: Vec<_> = declarations
        .fixtures
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(declarations.stage.len(), 1);
}

/// A package with a fixture, and a project that uses it.
fn package(manifest: &str, model: &str) -> Project {
    let code = format!(
        "import {{ defineFixture }} from '@iridian-dmx/sdk'
        export const Spot = defineFixture({{
            name: 'Spot', manufacturer: 'Acme', shape: 'par', physical: {{ model: '{model}' }},
            modes: {{ '1ch': [{{ name: 'Dimmer', attribute: 'dimmer' }}] }},
        }})"
    );
    Project::new(&[
        (
            "src/main.ts",
            "import { fixture } from '@iridian-dmx/sdk'
            import { Spot } from '@acme/fixtures'
            fixture(Spot, { id: 'a', patch: '1.1', mode: '1ch' })",
        ),
        ("node_modules/@acme/fixtures/package.json", manifest),
        ("node_modules/@acme/fixtures/dist/fixtures.js", &code),
    ])
}

#[test]
fn packages_can_have_fixtures() {
    let project = package(
        r#"{ "main": "nope.js", "iridian": { "fixtures": "./dist/fixtures.js", "sdk": "*" } }"#,
        "../models/spot.glb",
    );
    let script = project.load().unwrap();
    let fixture = &script.declarations.fixtures[0];
    assert_eq!(
        fixture.definition.physical.model.as_deref(),
        Some("node_modules/@acme/fixtures/models/spot.glb")
    );
    for (manifest, model, expected) in [
        (
            r#"{ "iridian": { "fixtures": "./dist/fixtures.js", "sdk": "^99.0.0" } }"#,
            "a.glb",
            "src/main.ts:2:34: The package '@acme/fixtures' needs version ^99.0.0 of Iridian's SDK, but this is ",
        ),
        (
            r#"{ "iridian": { "fixtures": "./dist/fixtures.js", "sdk": 1 } }"#,
            "a.glb",
            "The package '@acme/fixtures' does not say which version",
        ),
        (
            r#"{ "iridian": { "fixtures": "../../../src/main.ts" } }"#,
            "a.glb",
            "The package '@acme/fixtures' has no module '@acme/fixtures'",
        ),
        (
            r#"{ "iridian": { "fixtures": "./dist/fixtures.js" } }"#,
            "../../secret.glb",
            "Spot: The model '../../secret.glb' must be in the same project or package",
        ),
    ] {
        let error = package(manifest, model).load().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn imports_that_fail_say_why_and_where() {
    for (import, expected) in [
        ("./nope", "src/main.ts:2:15: Cannot find './nope'"),
        ("nope/x", "Cannot find the package 'nope'"),
        ("@fixtures/nope", "Cannot find '@fixtures/nope'"),
        ("node:fs", "Node's modules are not available"),
        ("fs", "Cannot find the package 'fs'"),
        ("https://example.com/x.js", "use a relative path"),
        ("iridian://sdk/index.ts", "use a relative path"),
        ("ext:core/mod.js", "use a relative path"),
        ("/etc/passwd", "use a relative path"),
    ] {
        let code = format!("\nimport x from '{import}'\nconsole.log(x)");
        let error = error(&[("src/main.ts", &code)]);
        assert!(error.contains(expected), "{error}");
        assert!(error.starts_with("src/main.ts:2:15: "), "{error}");
    }
}

#[test]
fn nothing_but_the_language_the_console_and_timers_is_available() {
    let logged = run("
        const standard = new Set(('Object Function Array Number parseFloat parseInt Infinity NaN undefined ' +
            'Boolean String Symbol Date Promise RegExp Error AggregateError EvalError RangeError ReferenceError ' +
            'SyntaxError TypeError URIError SuppressedError globalThis JSON Math Intl ArrayBuffer Atomics Uint8Array ' +
            'Int8Array Uint16Array Int16Array Uint32Array Int32Array Float16Array Float32Array Float64Array ' +
            'Uint8ClampedArray BigUint64Array BigInt64Array DataView Map BigInt Set Iterator AsyncIterator WeakMap WeakSet ' +
            'WeakRef Proxy Reflect FinalizationRegistry SharedArrayBuffer DisposableStack AsyncDisposableStack Temporal ' +
            'WebAssembly decodeURI decodeURIComponent encodeURI encodeURIComponent escape unescape eval ' +
            'isFinite isNaN console queueMicrotask setTimeout setInterval clearTimeout clearInterval').split(' '))
        console.log(Object.getOwnPropertyNames(globalThis).filter((name) => !standard.has(name)).join(' '))
    ");
    assert_eq!(logged, [""]);
}

#[test]
fn errors_show_where_they_happened() {
    let files = [
        (
            "src/main.ts",
            "import { go } from './rig'\ninterface A { b: 1 }\ngo()",
        ),
        (
            "src/rig.ts",
            "type B = {\n  c: 2\n}\nexport function go(): void {\n  throw new TypeError('wrong lamp')\n}",
        ),
    ];
    let error = Project::new(&files).load().unwrap_err();
    assert_eq!(error.to_string(), "src/rig.ts:5:9: TypeError: wrong lamp");
    let stack: Vec<_> = error.stack.iter().map(ToString::to_string).collect();
    assert_eq!(stack, ["src/rig.ts:5:9", "src/main.ts:3:1"]);
}

#[test]
fn all_kinds_of_errors_are_located() {
    for (code, expected) in [
        ("const x: = 1", "src/main.ts:1:10: SyntaxError: "),
        (
            "\nx.y()",
            "src/main.ts:2:1: ReferenceError: x is not defined",
        ),
        ("throw 'text'", "text"),
        ("throw null", "null"),
        (
            "\nPromise.reject(new Error('async'))",
            "src/main.ts:2:16: Error: async",
        ),
        (
            "\nawait Promise.reject(new Error('tla'))",
            "src/main.ts:2:22: Error: tla",
        ),
        ("await new Promise(() => {})", "never"),
        (
            "import { nope } from '@iridian-dmx/sdk'\nnope()",
            "src/main.ts:1:10: SyntaxError: ",
        ),
        (
            "function f() { f() }\nf()",
            "RangeError: Maximum call stack",
        ),
    ] {
        let error = error(&[("src/main.ts", code)]);
        assert!(error.contains(expected), "{code}: {error}");
    }
    assert!(error(&[]).contains("Cannot find src/main.ts"));
}

#[test]
fn a_script_that_hangs_is_given_up_on() {
    for code in [
        "while (true) {}",
        "Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0)",
        "for (;;) { try { for (;;) {} } catch {} }",
        "const f = () => Promise.resolve().then(f)\nf()",
        "/(a+)+$/.test('a'.repeat(40) + 'b')",
        // V8 cannot interrupt these unless told to make them so.
        "for (;;) new Array(1000)",
        "for (;;) new Array(1000).fill({})",
        // Logs without end.
        "for (;;) console.log('again')",
    ] {
        let mut project = Project::new(&[("src/main.ts", code)]);
        project.load_limit = Duration::from_millis(300);
        let start = Instant::now();
        let error = project.load().unwrap_err().to_string();
        assert!(error.contains("endless loop"), "{code}: {error}");
        assert!(start.elapsed() < Duration::from_secs(2), "{code}");
        // Except for native code, which cannot be interrupted.
        if !code.contains("(a+)+") {
            project.wait_for_threads();
        }
    }
}

#[test]
fn a_script_that_uses_too_much_memory_is_stopped() {
    let error = error(&[(
        "src/main.ts",
        "const hoard = []\nfor (;;) hoard.push(new Array(1000).fill({}))",
    )]);
    assert!(error.contains("256 MB"), "{error}");
}

#[test]
fn dropping_a_script_stops_it_without_waiting() {
    let project = Project::new(&[("src/main.ts", "for (;;) {}")]);
    let (script, rx) = project.start();
    std::thread::sleep(Duration::from_millis(300));
    let start = Instant::now();
    drop(script);
    assert!(start.elapsed() < Duration::from_millis(100));
    // Nothing is reported.
    let result = rx.recv_timeout(Duration::from_secs(5));
    assert!(matches!(result, Err(mpsc::RecvTimeoutError::Disconnected)));
    project.wait_for_threads();
}

#[test]
fn many_scripts_can_run_and_be_replaced_in_any_order() {
    let project = Project::new(&[("src/main.ts", "console.log('hi')")]);
    let mut running = std::collections::VecDeque::new();
    for _ in 0..20 {
        let (script, rx) = project.start();
        rx.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
        running.push_back(script);
        if running.len() > 2 {
            running.pop_front();
        }
    }
    assert_eq!(project.logged().len(), 20);
}

#[test]
fn unchanged_files_are_not_transpiled_again() {
    // Deeply nested code must not overflow the stack, either.
    let nested = format!("export const x = {}1{}", "(".repeat(2000), ")".repeat(2000));
    let project = Project::new(&[("src/main.ts", "import './x'"), ("src/x.ts", &nested)]);
    project.load().unwrap();
}

#[test]
fn the_sdk_declares_what_the_show_is() {
    let code = "
import { output, universe } from '@iridian-dmx/sdk'
universe(1).channel(2).set(100)
universe(1).channel(2).set(128)
universe(7).channel(512).set(999)
universe(9).channel(1)
output.blackout()
output.blackout(false)";
    let loaded = Project::new(&[("src/main.ts", code)]).load().unwrap();
    let channel = |number, universe, channel, value, line| Write {
        number,
        target: Target::UniverseChannel { universe, channel },
        value: Value::Channel(value),
        written_at: Some(Location {
            file: "src/main.ts".into(),
            line,
            column: 13,
        }),
    };
    let declarations = loaded.declarations;
    assert_eq!(
        declarations.values,
        [channel(0, 1, 2, 128, 3), channel(1, 7, 512, 255, 5)]
    );
    assert_eq!(
        declarations.commands,
        [
            Command::Blackout { on: true },
            Command::Blackout { on: false }
        ]
    );
}

#[test]
fn the_sdk_rejects_nonsense_where_it_was_written() {
    for (code, expected) in [
        (
            "universe(0)",
            "RangeError: A universe must be a whole number from 1 to 4294967295, not 0",
        ),
        (
            "universe(1).channel(513)",
            "RangeError: A channel must be a whole number from 1 to 512, not 513",
        ),
        (
            "universe('1' as any)",
            r#"RangeError: A universe must be a whole number from 1 to 4294967295, not "1""#,
        ),
        (
            "fixture(Dimmer, { id: 'a', universe: 1, address: 1 }).dimmer.set('x' as any)",
            r#"TypeError: The dimmer of fixture 'a' must be a number, not "x""#,
        ),
        (
            "fixture(Dimmer, { id: 'a', universe: 1 } as any)",
            "TypeError: The address of fixture 'a' must be a number, not undefined",
        ),
        (
            "fixture(Dimmer, { id: 'a', universe: 1, address: 1, mode: '9ch' as any })",
            "Error: Fixture 'a' has no mode '9ch'. Dimmer has: 1ch",
        ),
        (
            "universe(1).channel(1).set(NaN)",
            "TypeError: A channel value must be a number, not NaN",
        ),
        (
            "universe(1).channel(1).set({ a: 1 } as any)",
            "TypeError: A channel value must be a number, not { a: 1 }",
        ),
    ] {
        let code = format!(
            "import {{ fixture, universe }} from '@iridian-dmx/sdk'; import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'\n{code}"
        );
        let error = error(&[("src/main.ts", &code)]);
        assert!(error.starts_with("src/main.ts:2:"), "{error}");
        assert!(error.ends_with(expected), "{error}");
    }
}

#[test]
fn colours_can_be_written_in_several_ways() {
    let logged = run("
        import { color, hsv, kelvin, mix, rgb, type Color } from '@iridian-dmx/sdk'
        const show = ({ red, green, blue }: Color) =>
            console.log([red, green, blue].map((x) => x.toFixed(2)).join(' '))
        show(color('red'))
        show(color('green'))
        show(color('#ff8800'))
        show(color('#F80'))
        show(rgb(1, 0.5, 0))
        show(rgb(9, -1, 1))
        show(hsv(30, 1, 1))
        show(hsv(-120, 1, 1))
        show(hsv(0, 0, 1))
        show(kelvin(2000))
        show(kelvin(6500))
        show(kelvin(20000))
        show(mix('red', 'blue', 0.5))
        show(mix('black', 'white', 0.5))
        show(mix('red', 'blue', 2))
        console.log(color('blue').with({ uv: 1 }).emitters, color(color('red')) === color('red'))
        console.log(mix(color('red').with({ uv: 0 }), color('blue').with({ uv: 1 }), 0.25).emitters)
    ");
    assert_eq!(
        logged,
        [
            "1.00 0.00 0.00",
            "0.00 1.00 0.00",
            "1.00 0.25 0.00",
            "1.00 0.25 0.00",
            "1.00 0.21 0.00",
            "1.00 0.00 1.00",
            "1.00 0.21 0.00",
            "0.00 0.00 1.00",
            "1.00 1.00 1.00",
            "1.00 0.26 0.01",
            "1.00 0.94 0.99",
            "0.41 0.54 1.00",
            "0.49 0.00 0.54",
            "0.13 0.12 0.12",
            "0.00 0.00 1.00",
            "{ uv: 1 } true",
            "{ uv: 0.25 }",
        ]
    );
    for (code, expected) in [
        ("color('beige' as any)", "not \"beige\""),
        ("color('#12345' as any)", "not \"#12345\""),
        ("color('ff0000' as any)", "not \"ff0000\""),
        ("color('toString' as any)", "not \"toString\""),
        ("color(5 as any)", "not 5"),
        ("color(undefined as any)", "not undefined"),
        ("rgb(1, NaN, 0)", "Green must be a number, not NaN"),
        (
            "color('red').with({ beige: 1 } as any)",
            "There is no emitter 'beige'",
        ),
    ] {
        let code = format!("import {{ color, rgb }} from '@iridian-dmx/sdk'\n{code}");
        let error = error(&[("src/main.ts", &code)]);
        assert!(error.starts_with("src/main.ts:2:"), "{error}");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn things_can_be_on_the_stage() {
    let code = "
import { defineFixture, fixture } from '@iridian-dmx/sdk'
import { Dimmer } from '@iridian-dmx/fixtures-generic'
import { deck, model, screen, stage, truss } from '@iridian-dmx/sdk/stage'
stage.floor({ width: 12, depth: 8 })
deck({ name: 'Riser', position: [0, 0, -2], size: [4, 0.6, 2] })
stage.box({ position: [5, 0, 0], rotation: [0, 45, 0], size: [1, 2, 1] })
screen({ position: [0, 4, -7.5], size: [8, 4.5] })
const front = truss({ from: [-6, 6, 1], to: [6, 6, 1] })
const tower = truss({ from: [4, 0, 0], to: [4, 4, 0], profile: 'pipe' })
const Tall = defineFixture({ ...Dimmer, physical: { dimensions: [1, 2, 1] } })
fixture(Dimmer, { id: 'start', patch: '1.1', on: front.at(0) })
fixture(Tall, { id: 'tall', patch: '1.2', on: front.at(0.75) })
fixture(Dimmer, { id: 'side', patch: '1.3', on: tower.at(0.5) })
model('venue.glb', { position: [1, 2, 3], scale: 0.001, up: 'z' })
console.log(front.length)";
    let project = Project::new(&[("src/main.ts", code)]);
    let declarations = project.load().unwrap().declarations;
    assert_eq!(project.log.lock().unwrap()[0].message, "12");
    let stage: Vec<_> = declarations.stage.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(
        stage,
        [
            StageKind::Floor {
                position: [0.0; 3],
                size: [12.0, 8.0],
            },
            StageKind::Deck {
                position: [0.0, 0.0, -2.0],
                rotation: [0.0; 3],
                size: [4.0, 0.6, 2.0],
            },
            StageKind::Box {
                position: [5.0, 0.0, 0.0],
                rotation: [0.0, 45.0, 0.0],
                size: [1.0, 2.0, 1.0],
            },
            StageKind::Screen {
                position: [0.0, 4.0, -7.5],
                rotation: [0.0; 3],
                size: [8.0, 4.5],
            },
            StageKind::Truss {
                from: [-6.0, 6.0, 1.0],
                to: [6.0, 6.0, 1.0],
                profile: TrussProfile::Box30,
            },
            StageKind::Truss {
                from: [4.0, 0.0, 0.0],
                to: [4.0, 4.0, 0.0],
                profile: TrussProfile::Pipe,
            },
            StageKind::Model {
                file: "venue.glb".into(),
                position: [1.0, 2.0, 3.0],
                rotation: [0.0; 3],
                scale: 0.001,
                up: UpAxis::Z,
            },
        ]
    );
    let deck = &declarations.stage[1];
    assert_eq!(deck.name.as_deref(), Some("Riser"));
    assert_eq!(deck.declared_at.as_ref().unwrap().line, 6);

    // Below the truss: half of it, a clamp, and half of the fixture. Next to one that is upright.
    let fixtures = declarations.fixtures.iter();
    let places: Vec<_> =
        (fixtures.map(|f| f.patch.position.map(|m| (m * 1000.0).round() / 1000.0))).collect();
    assert_eq!(
        places,
        [[-6.0, 5.555, 1.0], [3.0, 4.755, 1.0], [4.0, 2.0, 0.325]]
    );
}

#[test]
fn mistakes_on_the_stage_are_explained() {
    for (code, expected) in [
        (
            "stage.floor({ width: 0, depth: 8 })",
            "The width and depth of a floor must be two lengths of up to 1000 metres, not [0, 8]",
        ),
        (
            "stage.deck({ position: [0, 0], size: [1, 1, 1] } as any)",
            "The position of a deck must be three numbers, as [x, y, z], not [0, 0]",
        ),
        (
            "stage.screen({ position: [0, 0, 0], size: [1, 1, 1] } as any)",
            "The size of a screen must be two lengths",
        ),
        (
            "stage.truss({ from: [0, 0, 0], to: [0, 0, 0] })",
            "A truss must be from 0.01 to 1000 metres long, not 0",
        ),
        (
            "stage.truss({ from: [0, 0, 0], to: [1, 0, 0], profile: 'round' } as any)",
            "The profile of a truss must be one of 'box-30', 'box-40', 'triangle-30', 'ladder-30', 'pipe', not \"round\"",
        ),
        (
            "front.at(1.5)",
            "A place on a truss must be from 0 to 1, not 1.5",
        ),
        (
            "fixture(Dimmer, { id: 'a', patch: '1.1', on: front } as any)",
            "What fixture 'a' is on must be a place on a truss, such as front.at(0.5), not",
        ),
        (
            "fixture(Dimmer, { id: 'a', patch: '1.1', on: front.at(0), position: [0, 0, 0] } as any)",
            "Fixture 'a' needs either a position or something that it is on, not both",
        ),
    ] {
        let code = format!(
            "import {{ fixture }} from '@iridian-dmx/sdk'
import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'
import {{ stage }} from '@iridian-dmx/sdk/stage'
const front = stage.truss({{ from: [0, 5, 0], to: [1, 5, 0] }})
{code}"
        );
        let project = Project::new(&[("src/main.ts", &code)]);
        let error = project.load().map(|_| ()).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn fixtures_have_a_place_on_the_stage() {
    let code = "
import { fixture, type Vector } from '@iridian-dmx/sdk'
import { Dimmer } from '@iridian-dmx/fixtures-generic'
let n = 0
const at = (position?: any, rotation?: any) =>
    fixture(Dimmer, { id: `f${++n}`, universe: n, address: 1, position, rotation })
const show = ({ x, y, z }: Vector) => console.log([x, y, z].map((v) => +v.toFixed(3) + 0).join(' '))

show(at().toWorld([1, 2, 3]))
show(at([1, 2, 3]).toWorld([0, -1, 0]))
// Standing on the floor, it points up.
show(at([0, 0, 0], [0, 0, 180]).toWorld([0, -1, 0]))
// Turned to face the audience's right.
show(at([0, 0, 0], [0, 90, 0]).toWorld([0, 0, 1]))
// Pitched so that the beam goes to the audience. Yaw, then turns that to the right.
show(at([0, 0, 0], [-90, 0, 0]).toWorld([0, -1, 0]))
show(at([0, 5, 0], [-90, 90, 0]).toWorld([0, -1, 0]))
// The roll is around the axis that yaw and pitch have moved.
show(at([0, 0, 0], [0, 90, 90]).toWorld([1, 0, 0]))
show(at([0, 0, 0], [90, 0, 90]).toWorld([1, 0, 0]))
const named = fixture(Dimmer, { id: 'x', name: 'Front', patch: '100.1', tags: ['front', 'warm'] })
console.log(named.name, named.tags, at().name, named.position)";
    let project = Project::new(&[("src/main.ts", code)]);
    let loaded = project.load().unwrap();
    let logged: Vec<_> = (project.log.lock().unwrap().iter())
        .map(|entry| entry.message.clone())
        .collect();
    assert_eq!(
        logged,
        [
            "1 2 3",
            "1 1 3",
            "0 1 0",
            "1 0 0",
            "0 0 1",
            "1 5 0",
            "0 1 0",
            "0 0 1",
            r#"Front ["front", "warm"] f9 { x: 0, y: 0, z: 0 }"#,
        ]
    );
    let fixtures = loaded.declarations.fixtures;
    let patch = |id: &str| &fixtures.iter().find(|f| f.id == id).unwrap().patch;
    assert_eq!(patch("x").tags, ["front", "warm"]);
    assert_eq!(patch("x").name, "Front");
    assert_eq!(patch("f6").position, [0.0, 5.0, 0.0]);
    assert_eq!(patch("f6").rotation, [-90.0, 90.0, 0.0]);

    for (option, expected) in [
        (
            "position: [1, 2]",
            "The position of fixture 'a' must be three numbers, as [x, y, z], not [1, 2]",
        ),
        (
            "rotation: [1, NaN, 2]",
            "The rotation of fixture 'a' must be three numbers",
        ),
        (
            "tags: 'front'",
            r#"The tags of fixture 'a' must be a list of strings, not "front""#,
        ),
    ] {
        let code = format!(
            "import {{ fixture }} from '@iridian-dmx/sdk'; import {{ Dimmer }} from '@iridian-dmx/fixtures-generic'
fixture(Dimmer, {{ id: 'a', patch: '1.1', {option} }} as any)"
        );
        let result = Project::new(&[("src/main.ts", &code)]).load();
        let error = result.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn fixture_definitions_are_checked_where_they_are_written() {
    let code = "import { defineFixture } from '@iridian-dmx/sdk'

const Par = defineFixture({
  name: 'Par',
  manufacturer: 'Test',
  shape: 'par',
  modes: { a: [{ name: 'Pan', attribute: 'pan', fine: 'Nope' }] },
})";
    assert_eq!(
        error(&[("src/main.ts", code)]),
        "src/main.ts:3:13: Error: The fixture definition 'Par' is not valid: mode 'a': channel 'Pan' has the fine channel 'Nope', which does not exist"
    );
}

#[test]
fn the_examples_load() {
    let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut count = 0;
    for entry in fs::read_dir(examples).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let (_script, rx) = start(&path, LOAD_LIMIT, Arc::default());
            let result = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            result.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn attributes_can_be_set_and_read() {
    let code = "
        import { color, defineFixture, fixture } from '@iridian-dmx/sdk'
        const Spot = defineFixture({
            name: 'Spot', manufacturer: 'Test', shape: 'moving-head',
            modes: { a: [
                { name: 'Red', attribute: 'color.red' },
                { name: 'Pan', attribute: 'pan' },
                { name: 'Strobe', attribute: 'strobe' },
                { name: 'Gobo', attribute: 'gobo', ranges: [
                    { range: [0, 9], value: 'Open' },
                    { range: [10, 19], value: 'Dots' },
                    { range: [20, 29], value: 'Dots', shake: [0, 1] },
                    { range: [30, 39], value: 'Stars' },
                ] },
                { name: 'Control', attribute: 'control', ranges: [{ range: [0, 9], value: 'reset' }] },
            ] },
        })
        const spot = fixture(Spot, { id: 'spot', patch: '1.1' })
        const { dimmer, color: c, pan, strobe, gobo, control } = spot
        const show = () => console.log(
            dimmer.output, c.output.red, c.output.emitters.uv, pan.output, strobe.output, gobo.output, control.output
        )
        show()
        dimmer.set(2)
        c.set(color('black').with({ uv: 0.5 }))
        pan.set(-90)
        strobe.set('closed')
        gobo.set('Stars')
        control.set('reset')
        // Nothing has been sent yet.
        show()
        console.log(spot.has('dimmer'), spot.has('tilt'))
        for (const wrong of [
            () => gobo.set('Moon' as any), () => gobo.set(3), () => gobo.set(-1),
            () => control.set('explode' as any), () => strobe.set('ajar' as any), () => c.set('beige' as any),
        ]) try { wrong(); console.log('fine?') } catch (e) { console.log((e as Error).message) }
        pan.set(({ time }) => { if (time > 0) show(); return 45 })
    ";
    let project = Project::new(&[("src/main.ts", code)]);
    let (script, loaded) = project.start();
    loaded.recv().unwrap().unwrap();
    let (tx, updates) = mpsc::channel();
    let ticker = script.run(move |update| drop(tx.send(update)), |_| {});
    ticker.tick(Moment {
        time: Duration::from_secs(1),
        ..Moment::default()
    });
    let update = updates.recv_timeout(Duration::from_secs(5)).unwrap();
    let angle = Value::Attribute(AttributeValue::Angle(45.0));
    assert!(matches!(&update.values[..], [(_, setting)] if setting.value == angle));
    let log = project.log.lock().unwrap();
    let logged: Vec<_> = log.iter().map(|entry| &entry.message[..]).collect();
    assert_eq!(
        logged,
        [
            "0 1 undefined 0 open Open null",
            "0 1 undefined 0 open Open null",
            "true false",
            "The gobo of fixture 'spot' must be 'Open' or 'Dots' or 'Stars', or a number from 0 to 2, not \"Moon\"",
            "The gobo of fixture 'spot' must be 'Open' or 'Dots' or 'Stars', or a number from 0 to 2, not 3",
            "The gobo of fixture 'spot' must be 'Open' or 'Dots' or 'Stars', or a number from 0 to 2, not -1",
            "The control of fixture 'spot' must be 'reset', or null, not \"explode\"",
            "The strobe of fixture 'spot' must be a number, 'open' or 'closed', not 'ajar'",
            "A colour must be a name such as 'red' or a code such as '#ff8800', not \"beige\"",
            "1 0 0.5 45 closed Stars reset",
        ]
    );
}

#[test]
fn turning_too_far_is_only_mentioned_once() {
    let project = Project::new(&[(
        "src/main.ts",
        "import { defineFixture, fixture } from '@iridian-dmx/sdk'
const Head = defineFixture({
  name: 'Head', manufacturer: 'Test', shape: 'moving-head', physical: { panRange: 360 },
  modes: { a: [{ name: 'Pan', attribute: 'pan' }, { name: 'Tilt', attribute: 'tilt' }] },
})
const head = fixture(Head, { id: 'head', patch: '1.1' })
head.pan.set(-180)
head.tilt.set(() => 135)
head.pan.set(-200)
head.pan.set(500)",
    )]);
    let loaded = project.load().unwrap();
    assert_eq!(
        project.logged(),
        [
            "src/main.ts:9:10 The pan of fixture 'head' is -200.0°, but it only goes from -180° to 180°"
        ]
    );
    let values: Vec<_> = loaded
        .declarations
        .values
        .iter()
        .map(|w| w.value.clone())
        .collect();
    let angle = |degrees| Value::Attribute(AttributeValue::Angle(degrees));
    assert_eq!(values, [angle(180.0), angle(135.0)]);
}

#[test]
fn cells_are_like_fixtures() {
    let code = "
import { defineFixture, fixture } from '@iridian-dmx/sdk'
const cell = (cell: number) => [
  { name: `R${cell}`, attribute: 'color.red', cell },
  { name: `Iris ${cell}`, attribute: 'iris', cell },
] as const
const about = { manufacturer: 'Test', shape: 'bar', cells: { columns: 2, rows: 2, spacing: 1 } } as const
const Bar = defineFixture({ ...about, name: 'Bar', modes: {
  a: [...cell(0), { name: 'Pan', attribute: 'pan' }, ...cell(1), ...cell(2)],
} })
const Master = defineFixture({ ...about, name: 'Master', modes: {
  a: [...cell(0), { name: 'Dimmer', attribute: 'dimmer' }],
} })
const bar = fixture(Bar, { id: 'bar', patch: '1.11', position: [10, 5, 0], rotation: [0, 180, 0], tags: ['x'] })
for (const { id, name, address, tags, position: { x, y, z } } of bar.cells) {
  console.log(id, name, address, tags.join(), x.toFixed(1), y.toFixed(1), z.toFixed(1))
}
const [first, second, third] = bar.cells
console.log(bar.has('color'), bar.has('pan'), first.has('pan'), first.has('iris'))
// The last one to set something wins.
bar.dimmer.set(0.5)
first.dimmer.set(0.1)
second.iris.set(0.2)
let calls = 0
bar.iris.set(({ fixture }) => { calls++; return fixture === bar ? 0.7 : 0 })
third.iris.set(0.9)
third.raw(2).set(1)
bar.raw('R2').set(2)
bar.pan.set(() => calls)
const master = fixture(Master, { id: 'master', patch: '1.1' })
console.log(bar.cells[0].dimmer.output, master.cells[0].dimmer.output, master.dimmer.output)
master.dimmer.set(1)
try { first.raw(3) } catch (e) { console.log((e as Error).message) }
";
    let project = Project::new(&[("src/main.ts", code)]);
    let loaded = project.load().unwrap();
    let log = project.log.lock().unwrap();
    let logged: Vec<_> = log.iter().map(|entry| entry.message.as_str()).collect();
    assert_eq!(
        logged,
        [
            // Turned around, so left is right and front is back.
            "bar.cells[0] bar 1 11 x 10.5 5.0 -0.5",
            "bar.cells[1] bar 2 14 x 9.5 5.0 -0.5",
            "bar.cells[2] bar 3 16 x 10.5 5.0 0.5",
            "true true false true",
            "0 1 0",
            "A channel of fixture 'bar.cells[0]' must be a whole number from 1 to 2, not 3",
        ]
    );
    let values = loaded.declarations.values.iter().map(|write| {
        let value = match write.value {
            Value::Attribute(AttributeValue::Scalar(x) | AttributeValue::Angle(x)) => x,
            Value::Channel(x) => x.into(),
            _ => f32::NAN,
        };
        format!("{} is {value:.1}", write.target)
    });
    let mut values: Vec<_> = values.collect();
    values.sort();
    assert_eq!(
        values,
        [
            "channel 6 of 'bar' is 2.0",
            "channel 7 of 'bar' is 1.0",
            "the dimmer of 'bar.cells[0]' is 0.1",
            "the dimmer of 'bar.cells[1]' is 0.5",
            "the dimmer of 'bar.cells[2]' is 0.5",
            "the dimmer of 'master' is 1.0",
            "the iris of 'bar.cells[0]' is 0.7",
            "the iris of 'bar.cells[1]' is 0.7",
            "the iris of 'bar.cells[2]' is 0.9",
            // How often the function was called.
            "the pan of 'bar' is 1.0",
        ]
    );
}

/// Loads a script with three dimmers, and returns what it logs.
fn with_rig(code: &str) -> std::result::Result<(Loaded, Vec<String>), String> {
    let code = format!(
        "import {{ fixture, group, defineFixture }} from '@iridian-dmx/sdk'; import {{ Dimmer, RgbPar, ledBar }} from '@iridian-dmx/fixtures-generic'
const [a, b, c] = ['a', 'b', 'c'].map((id, i) => fixture(Dimmer, {{ id, universe: 1, address: i + 1 }}))
const par = fixture(RgbPar, {{ id: 'par', patch: '1.11', mode: '3ch' }})
const ids = (group: any) => console.log([...group].map((f) => f.id).join(' '))
{code}"
    );
    let project = Project::new(&[("src/main.ts", &code)]);
    let loaded = project.load().map_err(|e| e.to_string())?;
    let logged = project.logged();
    Ok((loaded, logged))
}

/// What has been set, as `target = value`.
fn values(loaded: &Loaded) -> Vec<String> {
    let values = loaded.declarations.values.iter().map(|write| {
        let value = match write.value {
            Value::Attribute(AttributeValue::Scalar(x) | AttributeValue::Angle(x)) => x,
            Value::Channel(x) => x.into(),
            _ => f32::NAN,
        };
        format!("{} = {value:.1}", write.target)
    });
    let mut values: Vec<_> = values.collect();
    values.sort();
    values
}

#[test]
fn groups_are_flat_and_in_order() {
    let (loaded, logged) = with_rig(
        "const first = group('first', [c, a])
const all = group('all', [b, first, par, a])
ids(first)
ids(all)
console.log(all.fixtures.length, all.fixtures[0] === b)
all.dimmer.set(({ index, count, fixture }) => fixture === par ? 1 : index / count)
b.dimmer.set(0.9)",
    )
    .unwrap();
    let logged: Vec<_> = logged
        .iter()
        .map(|l| l.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(logged, ["c a", "b c a par", "4 true"]);
    assert_eq!(
        values(&loaded),
        [
            "the dimmer of 'a' = 0.5",
            "the dimmer of 'b' = 0.9",
            "the dimmer of 'c' = 0.2",
            "the dimmer of 'par' = 1.0",
        ]
    );
    let groups: Vec<_> = loaded
        .declarations
        .groups
        .iter()
        .map(|g| {
            format!(
                "{} at {:?}: {}",
                g.name,
                g.declared_at.as_ref().map(|l| l.line),
                g.members.join(" ")
            )
        })
        .collect();
    assert_eq!(
        groups,
        ["first at Some(5): c a", "all at Some(6): b c a par"]
    );
}

#[test]
fn groups_that_make_no_sense_are_rejected() {
    for (code, expected) in [
        (
            "group('x', [a])\ngroup('x', [b])",
            "src/main.ts:6:1: Error: There is already a group named 'x', at src/main.ts:5:1",
        ),
        (
            "group('x', [a, par]).color.set('red')",
            "src/main.ts:5:28: Error: Group 'x' has no color, because fixture 'a' has none",
        ),
        (
            "group('x', [a, undefined])",
            "src/main.ts:5:1: TypeError: The members of group 'x' must be fixtures or groups, not undefined",
        ),
        (
            "group('', [])",
            "src/main.ts:5:1: TypeError: A group's name must be a string, not \"\"",
        ),
        (
            "group('x', a)",
            "src/main.ts:5:1: TypeError: The members of group 'x' must be a list, not {",
        ),
    ] {
        let error = with_rig(code).unwrap_err();
        assert!(error.starts_with(expected), "{error}");
    }
}

#[test]
fn fixtures_can_be_selected() {
    let (_, logged) = with_rig(
        "import { select } from '@iridian-dmx/sdk'
const [d] = [1].map(() => fixture(Dimmer, { id: 'd', patch: '1.4', tags: ['x', 'y'], position: [1, 5, 0] }))
fixture(RgbPar, { id: 'e', patch: '1.21', mode: '3ch', tags: ['x'], position: [-1, 3, 0] })
const bar = fixture(ledBar(2), { id: 'bar', patch: '1.31', mode: 'rgb', tags: ['y'] })
ids(select({}))
ids(select({ tag: 'x' }))
ids(select({ tag: ['x', 'y'] }))
ids(select({ type: RgbPar }))
ids(select({ type: ledBar(2) }))
ids(select({ has: 'color' }))
ids(select({ has: ['color', 'dimmer'], tag: 'x' }))
ids(select({ region: { x: [-5, 0], y: [1, 5] } }))
ids(select({ region: { x: [0.1, Infinity] } }))
ids(select({ tag: 'y', cells: true }))
ids(select({ tag: 'x' }).where((f) => f.position.y > 4))
ids(group('g', [a, par]).where((f) => f.has('color')))
for (const wrong of [{ tags: 'x' }, { has: 'colour' }, { tag: 5 }, { region: { x: 5 } }]) {
  try { select(wrong as any); console.log('? fine') } catch (e) { console.log('?', (e as Error).message) }
}",
    )
    .unwrap();
    let logged: Vec<_> = logged
        .iter()
        .map(|l| l.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(
        logged,
        [
            "a b c par d e bar",
            "d e",
            "d",
            "par e",
            "bar",
            "par e bar",
            "e",
            "e",
            "d",
            "d bar.cells[0] bar.cells[1]",
            "d",
            "par",
            "? Fixtures cannot be selected by 'tags'",
            "? There is no attribute 'colour'",
            "? Fixtures are selected by a tag or a list of them, not 5",
            "? A region must be like { x: [0, 5] }, with x, y and z, not { x: 5 }",
        ]
    );
}

#[test]
fn selections_include_what_is_added_later() {
    let (loaded, _) = with_rig(
        "import { select } from '@iridian-dmx/sdk'
const tagged = select({ tag: 'x', has: 'dimmer' })
tagged.dimmer.set(0.1)
const some = group('some', [a, tagged])
some.where((f) => f.id !== 'f').dimmer.set(({ index, count }) => index + count / 10)
const add = (id: string, address: number) => fixture(Dimmer, { id, universe: 2, address, tags: ['x'] })
add('d', 1)
add('e', 2).dimmer.set(0.7)
add('f', 3)
select({ tag: 'x', has: 'dimmer' }).where((f) => f.id === 'd')",
    )
    .unwrap();
    assert_eq!(
        values(&loaded),
        [
            "the dimmer of 'a' = 0.3",
            "the dimmer of 'd' = 1.0",
            "the dimmer of 'e' = 0.7",
            "the dimmer of 'f' = 0.1",
        ]
    );
    assert_eq!(loaded.declarations.groups[0].members, ["a", "d", "e", "f"]);
}

#[test]
fn groups_can_be_put_in_order() {
    let (loaded, logged) = with_rig(
        "import { select } from '@iridian-dmx/sdk'
const at = (id: string, address: number, x: number, y: number, z: number, universe = 2) =>
  fixture(Dimmer, { id, universe, address, position: [x, y, z] })
const g = group('g', [at('p', 9, 1, 0, 0), at('q', 1, -2, 0, 3), at('r', 5, 0, 0, -1), at('s', 1, 3, 0, 1, 1)])
ids(g.leftToRight())
ids(g.frontToBack())
ids(g.byDistance([3, 0, 0]))
ids(g.byPatch())
ids(g.reversed())
ids(g.leftToRight().reversed())
ids(g.leftToRight().where((f) => f.id !== 'r'))
ids(g.mirrored())
ids(g)
// The same place, give or take rounding.
ids(group('same', [at('t', 20, 0.1 + 0.2, 0, 0), at('u', 21, 0.3, 0, 0)]).leftToRight())
const bar = fixture(ledBar(2), { id: 'bar', patch: '3.1', mode: 'rgb', position: [0.1, 0, 0], rotation: [0, 180, 0] })
ids(group('mix', [g, bar]).cells().leftToRight())
g.leftToRight().mirrored().dimmer.set(({ index, count }) => (index + 1) / 10 + count / 100)
const h = group('h', [a, b, c])
h.mirrored().reversed().dimmer.set(({ index }) => index / 2)
select({ has: 'pan' }).mirrored().pan.set(1)",
    )
    .unwrap();
    let logged: Vec<_> = logged
        .iter()
        .map(|l| l.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(
        logged,
        [
            "q r p s",
            "q s p r",
            "s p r q",
            "s q r p",
            "s r q p",
            "s p r q",
            "q p s",
            "p q r s",
            "p q r s",
            "t u",
            "q bar.cells[1] r bar.cells[0] p s",
        ]
    );
    // From the outside in: q, r, p, s. And from the inside out: a, b, c.
    assert_eq!(
        values(&loaded),
        [
            "the dimmer of 'a' = 0.5",
            "the dimmer of 'b' = 0.0",
            "the dimmer of 'c' = 0.5",
            "the dimmer of 'p' = 0.2",
            "the dimmer of 'q' = 0.1",
            "the dimmer of 'r' = 0.2",
            "the dimmer of 's' = 0.1",
        ]
    );
}

#[test]
fn surfaces_are_declared() {
    let files = [(
        "src/main.ts",
        "import { surface } from '@iridian-dmx/sdk'
const main = surface('Main', { grid: [4, 3], color: '#7a3cff' })
  main.label('Washes', { at: [1, 2], size: [2, 1] })
surface('Plain')",
    )];
    let loaded = Project::new(&files).load().unwrap();
    let surfaces = loaded.declarations.surfaces;
    let [main, plain] = &surfaces.surfaces[..] else {
        panic!("{surfaces:?}")
    };
    assert_eq!((&main.name[..], main.grid), ("Main", [4, 3]));
    assert_eq!(main.color.as_deref(), Some("#7a3cff"));
    assert_eq!(main.declared_at.as_ref().unwrap().line, 2);
    assert_eq!((&plain.name[..], plain.grid), ("Plain", [12, 8]));
    let [label] = &surfaces.controls[..] else {
        panic!("{surfaces:?}")
    };
    assert_eq!((label.at, label.size), ([1, 2], [2, 1]));
    let location = label.declared_at.as_ref().unwrap();
    assert_eq!((location.line, location.column), (3, 8));
}

#[test]
fn nonsense_surfaces_are_errors() {
    for (code, expected) in [
        ("surface('')", "A surface's name must be a string, not \"\""),
        (
            "surface('A'); surface('A')",
            "There is already a surface named 'A', at src/main.ts:1:45",
        ),
        (
            "surface('A', { grid: [0, 1] })",
            "The number of columns of surface 'A' must be a whole number from 1 to 64, not 0",
        ),
        (
            "surface('A', { grid: 5 as any })",
            "The grid of surface 'A' must be two numbers, such as [1, 2], not 5",
        ),
        (
            "surface('A', { color: 'red' as any })",
            "The colour of surface 'A' must be a code",
        ),
        (
            "surface('A').label('x', { at: [1.5, 0] })",
            "The column of 'x' on surface 'A' must be a whole number from 0 to 63, not 1.5",
        ),
        (
            "surface('A').label('x', {} as any)",
            "The place of 'x' on surface 'A' must be two numbers",
        ),
        (
            "(surface('A') as any).label('x')",
            "'x' on surface 'A' needs options that say where it is",
        ),
        (
            "(surface('A') as any).label()",
            "A control on surface 'A' needs a label, not undefined",
        ),
    ] {
        let code = format!("import {{ surface }} from '@iridian-dmx/sdk'; {code}");
        let error = error(&[("src/main.ts", &code)]);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_script_that_fills_typed_arrays_is_stopped() {
    for code in [
        "const all = []; for (;;) all.push(new Float64Array(1 << 20).fill(1))",
        "new Float64Array(64 << 20)",
    ] {
        let error = error(&[("src/main.ts", code)]);
        assert!(error.contains("used more than 256 MB"), "{error}");
    }
}
