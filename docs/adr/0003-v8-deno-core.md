# ADR-0003: Embed V8 via deno_core for user scripts

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

User TypeScript must run alongside a 44 Hz real-time engine. Options were deno_core (V8), rquickjs (QuickJS), and Boa.

## Decision

Use **deno_core** (V8), with `swc` for TS transpilation. Scripts run on a separate thread from the engine, guarded by a watchdog using `terminate_execution`. This is to be validated by the M0 spike (latency per callback, reload time, binary size).

## Consequences

- JIT performance for heavy user callbacks. A mature engine.
- A larger binary (~30–40 MB). V8 upgrades follow deno_core releases.
- Pure generator expressions are compiled to native evaluators anyway, which limits how much real-time work depends on JS.

## Findings from the M0 spike

Measured for [#4](https://github.com/esaiaswestberg/iridian/issues/4) on 2026-12-06 with deno_core 0.413, in a release build on a MacBook with an M5, 16 GB, on battery. The prototype is in [`spikes/deno-core`](../../spikes/deno-core/).

**Conclusion: confirmed.** Performance is well inside the budget. Robustness depends on the requirements below, because a fatal V8 error ends the whole app, including DMX output.

### Performance

1,000 distinct callbacks per frame, paced at 44 Hz for 60 s per row. Times are the round trip from the engine to the script and back. The frame budget is 22.7 ms.

| How values cross between Rust and JS | p50 | p99 | Max |
|---|---|---|---|
| One call per frame, results in a typed array | 0.52 ms | 0.95 ms | 9.8 ms |
| One call per frame, one op per value | 0.58 ms | 1.0 ms | 26.9 ms |
| One call per callback | 0.79 ms | 1.2 ms | 9.5 ms |
| One call per frame, callbacks that allocate objects | 1.8 ms | 2.9 ms | 19.1 ms |

| Operation | p50 | p99 | Max |
|---|---|---|---|
| Reload 50 modules (351 KB), everything transpiled, to first frame | 20 ms | 44 ms | 44 ms |
| The same with a transpile cache and one file edited | 8.2 ms | 8.3 ms | 8.3 ms |
| Watchdog: terminate until a looping script stops | 0.01 ms | 0.04 ms | 0.04 ms |
| Watchdog: rebuild to first frame | 8.4 ms | 9.3 ms | 9.3 ms |
| Watchdog: hang to first new frame, including the 250 ms limit | 264 ms | 266 ms | 266 ms |

- **Memory:** 27 MB resident for the process, unchanged after 300 more reloads.
- **Binary size:** V8 adds about 44 MB and swc about 10 MB, so 54 MB rather than the 30–40 MB estimated above. The prototype compresses to 20 MB.

### Requirements

1. **A new isolate on a new thread for every load.** Isolates on one thread must be dropped in reverse order of creation, so swapping old for new on a single script thread crashes the process. With separate threads, the old script kept serving frames through 50 reloads without missing one.
2. **Create every isolate inside a tokio runtime.** Otherwise deno_core aborts the process when V8 posts a delayed task.
3. **Sign the app with `com.apple.security.cs.allow-jit`.** Under the hardened runtime, which notarization requires, V8 otherwise crashes at startup.
4. **Never wait for a terminated script.** Most stop within 50 ms, but a native sort of 30 million numbers took 1.2 s and building one huge array took 3.4 s. Recovery must start the replacement straight away and let the old thread finish by itself.
5. **Batch values in a typed array** and cache transpiled code.
6. **Exempt the first frame after a load from the 5 ms budget.** It takes 4–10 ms, before V8 has optimised the code.
7. **Turn off V8's loop unrolling** (`--no-turboshaft-loop-unrolling`). Found in [#18](https://github.com/esaiaswestberg/iridian/issues/18), after the spike: with it on, V8 compiles some endless loops, such as `for (;;) new Array(1000)`, so that `terminate_execution` has no effect. They would run until V8 is out of memory and ends the app. With it off, all of 104 kinds of endless loop could be stopped.

### Remaining risk: memory

None of the 21 hostile scripts crashed the process, but the 256 MB heap limit is soft:

- The prototype handles the limit by terminating the script and raising the limit while it unwinds, because V8 aborts the process if it hits a limit that is not raised. A native call does not stop until it returns, and can use far more meanwhile. `JSON.stringify` reached 4.4 GB when the watchdog was set to 15 s instead of 250 ms.
- Typed arrays are not counted. A script allocated 2.9 GB of them unhindered.

Running scripts in a separate process would keep a script crash from stopping output, at the cost of inter-process communication and a more complex build.

**Decision:** scripts stay in-process, and we accept the remaining risk. To reduce it, the app monitors its own memory use and terminates a runaway script. The interface between script and engine stays message-based, so that scripts can move to a separate process later.

### Engine timing

The 44 Hz loop woke a median of 4 ms late, and up to 10 ms, **with no V8 running**. This comes from macOS scheduling an ordinary thread. The engine thread's planned real-time policy has to solve it, and the spike did not test that. It does: see [the engine's measured timing](../architecture/engine.md#measured-timing).
