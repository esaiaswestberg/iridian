//! Spike #4: is V8 via deno_core fast and safe enough for user scripts? See ADR-0003.

mod engine;
mod project;
mod script;

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::Ordering::*, mpsc},
    time::{Duration, Instant},
};

use deno_core::JsRuntime;
use script::{Cache, Script};

const HARD_LIMIT: Duration = Duration::from_millis(250);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // V8 wants its platform set up before any thread creates an isolate.
    JsRuntime::init_platform(None);
    let dir = std::env::temp_dir().join("iridian-spike-project");
    match args.get(1).map(String::as_str) {
        Some("frames") => {
            project::generate(&dir);
            let secs = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
            for mode in ["batch", "ops", "each", "alloc"] {
                frames(&dir, mode, Duration::from_secs(secs));
            }
        }
        Some("reload") => {
            project::generate(&dir);
            reload(&dir);
        }
        Some("watchdog") => {
            project::generate(&dir);
            watchdog(&dir);
        }
        Some("cases") => cases(HARD_LIMIT),
        // Long enough that the heap limit acts first.
        Some("heap") => cases(Duration::from_secs(15)),
        Some("swap") => swap(),
        Some("baseline") => baseline(),
        Some("case") => case(&args[2], Duration::from_millis(args[3].parse().unwrap())),
        _ => eprintln!(
            "usage: spike-deno-core baseline | frames [seconds] | reload | watchdog | cases | heap | swap"
        ),
    }
}

fn stats(label: &str, mut v: Vec<Duration>) {
    v.sort();
    let at = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize].as_secs_f64() * 1e3;
    println!(
        "  {label:<34} n={:<5} p50 {:>8.3}  p99 {:>8.3}  max {:>8.3} ms",
        v.len(),
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

fn rss_mb() -> f64 {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap()
        / 1024.0
}

/// Runs 1,000 callbacks per frame at a real 44 Hz pace.
fn frames(dir: &Path, mode: &'static str, length: Duration) {
    let shared = engine::Shared::new();
    let (tx, rx) = mpsc::sync_channel(1);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (dir, s) = (dir.to_owned(), shared.clone());
    let script = std::thread::spawn(move || {
        let (mut script, _) = Script::load(&dir, None).unwrap();
        let tick = script.function(match mode {
            "ops" => "tickOps",
            "each" => "push",
            "alloc" => "tickAlloc",
            _ => "tickBatch",
        });
        let out = script.out_array();
        let callbacks = script.rt.execute_script("<cb>", "callbacks").unwrap();
        let mut bytes = vec![0u8; project::CALLBACKS * 8];
        let mut each = vec![0.0; project::CALLBACKS];
        let (mut exec, mut trip, mut pump) = (vec![], vec![], vec![]);
        ready_tx.send(()).unwrap();
        for frame in rx.iter() {
            let frame: engine::Frame = frame;
            let t = Instant::now();
            assert!(script.call(&tick, frame.number as f64 / 44.0, 0.5));
            match mode {
                "each" => {
                    script.call_each(&callbacks, &mut each);
                    for (b, v) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(&each) {
                        b.copy_from_slice(&v.to_ne_bytes());
                    }
                }
                "ops" => {
                    let state = script.rt.op_state();
                    for (b, v) in bytes
                        .as_chunks_mut::<8>()
                        .0
                        .iter_mut()
                        .zip(&state.borrow().borrow::<script::OpValues>().0)
                    {
                        b.copy_from_slice(&v.to_ne_bytes());
                    }
                }
                _ => script.copy_out(&out, &mut bytes),
            }
            s.publish(&bytes, frame.number);
            exec.push(t.elapsed());
            trip.push(frame.sent.elapsed());
            let t = Instant::now();
            script.pump().unwrap();
            pump.push(t.elapsed());
        }
        assert!(
            bytes.iter().any(|b| *b != 0),
            "callbacks produced no values"
        );
        (exec, trip, pump)
    });
    ready_rx.recv().unwrap();
    let engine = engine::run(shared.clone(), tx);
    std::thread::sleep(length);
    shared.stop.store(true, Relaxed);
    let report = engine.join().unwrap();
    let (exec, trip, pump) = script.join().unwrap();
    println!("{mode}: {} frames, {} stale", report.frames, report.stale);
    println!("  first 3 frames: {:?}", &exec[..3]);
    stats("script execution", exec);
    stats("round trip (engine → script → engine)", trip);
    stats("event loop pump", pump);
    stats("engine lateness", report.lateness);
}

fn reload(dir: &Path) {
    let run = |label: &str, cache: Option<Cache>, edit: bool| {
        let (mut create, mut load, mut eval, mut first, mut total, mut dropped) =
            (vec![], vec![], vec![], vec![], vec![], vec![]);
        for i in 0..50 {
            if edit {
                let p = dir.join("part7.ts");
                let s = std::fs::read_to_string(&p).unwrap();
                std::fs::write(&p, format!("{s}\n// edit {i}\n")).unwrap();
            }
            let (dir, cache) = (dir.to_owned(), cache.clone());
            let r = std::thread::spawn(move || {
                let t = Instant::now();
                let (mut s, times) = Script::load(&dir, cache).unwrap();
                let f = s.function("tickBatch");
                let t1 = Instant::now();
                assert!(s.call(&f, 0.0, 0.5));
                let (first, total) = (t1.elapsed(), t.elapsed());
                let t2 = Instant::now();
                drop(f);
                drop(s);
                (times, first, total, t2.elapsed())
            })
            .join()
            .unwrap();
            create.push(r.0.create);
            load.push(r.0.load);
            eval.push(r.0.evaluate);
            first.push(r.1);
            total.push(r.2);
            dropped.push(r.3);
        }
        println!("{label}");
        stats("create isolate", create);
        stats("read + transpile + compile", load);
        stats("evaluate", eval);
        stats("first frame, cold", first);
        stats("TOTAL to first frame", total);
        stats("dispose", dropped);
    };
    run("transpile everything", None, false);
    let cache = Cache::default();
    drop(
        std::thread::spawn({
            let (d, c) = (dir.to_owned(), cache.clone());
            move || drop(Script::load(&d, Some(c)).unwrap())
        })
        .join(),
    );
    run(
        "transpile cache, one file edited",
        Some(cache.clone()),
        true,
    );

    let size: u64 = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    println!("project source: {} KB", size / 1024);
    println!("memory over reloads:");
    for i in 0..=300 {
        if i % 100 == 0 {
            println!("  after {i:>3} more: {:.0} MB resident", rss_mb());
        }
        let (d, c) = (dir.to_owned(), cache.clone());
        std::thread::spawn(move || drop(Script::load(&d, Some(c)).unwrap()))
            .join()
            .unwrap();
    }

    println!("old runtime serves frames while 50 reloads happen on other threads:");
    let (tx, rx) = mpsc::sync_channel(1);
    let shared = engine::Shared::new();
    let (d, c, s) = (dir.to_owned(), cache.clone(), shared.clone());
    let (ready_tx, ready_rx) = mpsc::channel();
    let old = std::thread::spawn(move || {
        let (mut script, _) = Script::load(&d, Some(c)).unwrap();
        let f = script.function("tickBatch");
        ready_tx.send(()).unwrap();
        let mut trip = vec![];
        for frame in rx.iter() {
            let frame: engine::Frame = frame;
            assert!(script.call(&f, 0.0, 0.5));
            s.completed.store(frame.number, Release);
            trip.push(frame.sent.elapsed());
        }
        trip
    });
    ready_rx.recv().unwrap();
    let engine = engine::run(shared.clone(), tx);
    for _ in 0..50 {
        let (d, c) = (dir.to_owned(), cache.clone());
        std::thread::spawn(move || drop(Script::load(&d, Some(c)).unwrap()))
            .join()
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    shared.stop.store(true, Relaxed);
    let report = engine.join().unwrap();
    println!("  {} frames, {} stale", report.frames, report.stale);
    stats("old runtime round trip", old.join().unwrap());
    stats("engine lateness", report.lateness);
}

/// Hangs the script, terminates it, and rebuilds from cached code, with the engine running.
fn watchdog(dir: &Path) {
    let cache = Cache::default();
    let shared = engine::Shared::new();
    let (tx, _rx) = mpsc::sync_channel(1);
    let engine = engine::run(shared.clone(), tx);
    let (mut detect, mut stop, mut rebuild, mut total) = (vec![], vec![], vec![], vec![]);
    for _ in 0..50 {
        let (d, c) = (dir.to_owned(), cache.clone());
        let (handle_tx, handle_rx) = mpsc::channel();
        let hung = std::thread::spawn(move || {
            let (mut s, _) = Script::load(&d, Some(c)).unwrap();
            let f = s.function("(() => { while (true) {} })");
            handle_tx
                .send((s.rt.v8_isolate().thread_safe_handle(), Instant::now()))
                .unwrap();
            assert!(!s.call(&f, 0.0, 0.0));
            Instant::now()
        });
        let (handle, started) = handle_rx.recv().unwrap();
        // The real watchdog would poll like this rather than know when the call started.
        while started.elapsed() < HARD_LIMIT {
            std::thread::sleep(Duration::from_millis(5));
        }
        let fired = Instant::now();
        handle.terminate_execution();
        let stopped = hung.join().unwrap();
        let (d, c) = (dir.to_owned(), cache.clone());
        std::thread::spawn(move || {
            let (mut s, _) = Script::load(&d, Some(c)).unwrap();
            let f = s.function("tickBatch");
            assert!(s.call(&f, 0.0, 0.5));
            Instant::now()
        })
        .join()
        .map(|done: Instant| {
            detect.push(fired - started);
            stop.push(stopped - fired);
            rebuild.push(done - stopped);
            total.push(done - started);
        })
        .unwrap();
    }
    shared.stop.store(true, Relaxed);
    let report = engine.join().unwrap();
    stats("hang → terminate (250 ms limit)", detect);
    stats("terminate → script stopped", stop);
    stats("rebuild to first frame", rebuild);
    stats("TOTAL hang → first frame", total);
    stats("engine lateness", report.lateness);
}

const CASES: &[(&str, &str)] = &[
    ("infinite loop", "while (true) {}"),
    (
        "loop swallowing errors",
        "while (true) { try { while (true) {} } catch {} }",
    ),
    (
        "loop in finally",
        "try { while (true) {} } finally { while (true) {} }",
    ),
    ("backtracking regex", "/^(a+)+$/.test('a'.repeat(60) + 'b')"),
    (
        "endless microtasks",
        "const f = () => Promise.resolve().then(f); f()",
    ),
    ("infinite recursion", "const f = () => f(); f()"),
    (
        "sort 30M numbers",
        "const a = new Float64Array(3e7).map(Math.random); for (;;) a.sort((x, y) => Math.random() - 0.5)",
    ),
    (
        "native sort 100M numbers",
        "const a = new Float64Array(1e8).map(Math.random); for (let i = 0; ; i++) { a[0] = i; a.sort() }",
    ),
    ("huge BigInt power", "globalThis.x = 3n ** (2n ** 26n)"),
    (
        "huge BigInt to string",
        "globalThis.x = (1n << (2n ** 26n)).toString()",
    ),
    (
        "string search",
        "const s = 'a'.repeat(5e7); for (;;) s.indexOf('a'.repeat(2e7) + 'b')",
    ),
    (
        "Atomics.wait",
        "Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0)",
    ),
    (
        "leak objects",
        "const a = []; for (;;) a.push({ x: [1, 2, 3] })",
    ),
    (
        "leak strings",
        "const a = []; for (let i = 0; ; i++) a.push(('k' + i).repeat(1000).split('').join('-'))",
    ),
    (
        "leak Map entries",
        "const m = new Map(); for (let i = 0; ; i++) m.set(i, {})",
    ),
    (
        "push numbers forever",
        "const a = []; for (let i = 0; ; i++) a.push(i + 0.5)",
    ),
    (
        "grow a string forever",
        "let s = 'x'; for (;;) { s += s + 'y'; s.charCodeAt(5) }",
    ),
    (
        "one huge array",
        "globalThis.x = new Array(1e8).fill({}).map(() => ({}))",
    ),
    (
        "one oversized array",
        "globalThis.x = Array.from({ length: 1e9 }, () => 1.5)",
    ),
    (
        "huge JSON",
        "let o = { a: 1 }; for (let i = 0; i < 40; i++) o = { a: o, b: o }; JSON.stringify(o)",
    ),
    (
        "3 GB of typed arrays",
        "const a = []; for (let i = 0; i < 30; i++) a.push(new Uint8Array(1e8).fill(1)); globalThis.x = a",
    ),
];

/// Runs each hostile script in its own process, because some may take the process down.
fn cases(limit: Duration) {
    let exe: PathBuf = std::env::current_exe().unwrap();
    println!("hostile scripts, 256 MB heap limit, {limit:?} hard limit:");
    for (name, _) in CASES {
        let mut child = Command::new(&exe)
            .args(["case", name, &limit.as_millis().to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break Some(s);
            }
            if start.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let err = std::io::read_to_string(child.stderr.unwrap()).unwrap();
        let out = std::io::read_to_string(child.stdout.unwrap()).unwrap();
        let verdict = match status {
            None => "STILL RUNNING after 20 s".to_string(),
            Some(s) if !s.success() => format!(
                "PROCESS DIED: {s}; {}",
                err.lines()
                    .find(|l| l.contains("ERROR") || l.contains("Fatal") || l.contains("panicked"))
                    .or(err.lines().next())
                    .unwrap_or("")
            ),
            Some(_) => out.trim().replace('\n', ", "),
        };
        println!("  {name:<26} {verdict}");
    }
}

fn case(name: &str, limit: Duration) {
    let code = CASES.iter().find(|(n, _)| *n == name).unwrap().1;
    let (tx, rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut s = Script::new(None);
        tx.send((s.rt.v8_isolate().thread_safe_handle(), Instant::now()))
            .unwrap();
        let r = s.rt.execute_script("<case>", code);
        let r = r.map_err(|e| e.to_string()).and_then(|_| s.pump());
        let result = match r {
            Ok(_) => "finished".to_string(),
            Err(e) => e
                .to_string()
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(60)
                .collect(),
        };
        done_tx.send((Instant::now(), result)).unwrap();
    });
    let (handle, started) = rx.recv().unwrap();
    let mut fired = None;
    let (ended, result) = match done_rx.recv_timeout(limit) {
        Ok(r) => r,
        Err(_) => {
            fired = Some(Instant::now());
            handle.terminate_execution();
            done_rx.recv().unwrap()
        }
    };
    match fired {
        None => println!(
            "ended by itself after {:.0} ms: {result}",
            (ended - started).as_secs_f64() * 1e3
        ),
        Some(f) => println!(
            "stopped {:.1} ms after terminate: {result}",
            (ended - f).as_secs_f64() * 1e3
        ),
    }
    println!("rss {:.0} MB", rss_mb());
}

/// The engine loop alone, to tell V8's effect on its timing from macOS's.
fn baseline() {
    let shared = engine::Shared::new();
    let (tx, _rx) = mpsc::sync_channel(1);
    let engine = engine::run(shared.clone(), tx);
    std::thread::sleep(Duration::from_secs(30));
    shared.stop.store(true, Relaxed);
    stats(
        "engine lateness, no V8 running",
        engine.join().unwrap().lateness,
    );
}

/// What a naive hot reload would do: replace the runtime on the same thread.
fn swap() {
    let old = Script::new(None);
    let _new = Script::new(None);
    drop(old);
    println!("swapped");
}
