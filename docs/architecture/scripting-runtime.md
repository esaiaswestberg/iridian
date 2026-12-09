# Scripting runtime

## Engine choice

User code is TypeScript, executed in **V8 via `deno_core`** ([ADR-0003](../adr/0003-v8-deno-core.md)). TypeScript is transpiled with `swc` (type-stripping, no type-check) on load. Type-checking runs separately (see below).

## Environment

- An ES module graph rooted at the manifest `entry`.
- `@iridian-dmx/sdk` is provided by the runtime as a built-in module. The SDK's JS half calls into Rust through deno_core **ops**.
- Bare specifiers resolve to `node_modules/`, for packages that contain ES modules. (Future: CommonJS packages, through a small shim.) `@fixtures/*` resolves to `fixtures/`. A package made for Iridian says so in its `package.json`: see [fixture packages](../guide/fixture-libraries.md#iridian-fixture-packages).
- **No** Node or Deno built-ins (`fs`, `net`, `process`, `fetch`). The sandbox can only reach the outside world through the SDK. (Future: a capability-gated `fetch` for HTTP integrations.)
- Timers: `setTimeout`/`setInterval` are provided, driven by the engine clock. They are called in the first frame that is due after their time, and are gone after a reload. They don't start until the code has loaded, so top-level code can't `await` one.
- `console.*` goes to the app's Log panel, with source locations.

## Lifecycle

1. **Load:** transpile and evaluate the module graph. Declarations register into a *pending show graph*.
2. **Validate:** check for patch overlaps, duplicate ids, surface overlaps and unknown modes.
3. **Commit:** diff the pending graph against the live graph and send it to the engine atomically at a frame boundary.
4. **Run:** the engine evaluates. The script thread services callbacks, signal computations, events and timers.

## Hot reload

- A file watcher (debounced, ~100 ms) detects changes in `src/`, `fixtures/` and `iridian.json`.
- v1 strategy: **re-evaluate the whole module graph in a fresh V8 isolate on its own thread**, then diff-commit. A full re-evaluation is simpler and more predictable than module-level HMR, and takes about 20 ms for 50 modules. The new thread is needed because isolates sharing a thread cannot be swapped ([ADR-0003](../adr/0003-v8-deno-core.md)).
- **State carry-over by identity:** controls (by surface + label/id), effects (by name), cue stacks (by name plus current cue name), and layers keep their runtime state if a declaration with the same identity exists after reload.
- On a load error, the old isolate stays live, and the error and its location are reported.

## Type-checking

The app bundles TypeScript 7's native compiler ([ADR-0013](../adr/0013-typescript-native-sidecar.md)). Whenever code is loaded, it checks the whole project in a separate process with a low priority, which takes about 40 ms. New errors are warnings in the log, and their number is in the status bar. Code with type errors runs all the same, unless Show Lock is on.

When a project is opened, Iridian writes the typings of the SDK to `.iridian/types/`, and settings that refer to them to `.iridian/tsconfig.json`. If the project has no `tsconfig.json`, it gets one that extends those, so that other editors find the typings, too. Nothing has to be installed.

## A frame

Each frame, the SDK does this, in order:

1. **Take in** everything that has happened since the last frame (moved controls, MIDI, ...), all at once.
2. **Call handlers:** events, timers, and then `onChange` until nothing changes any more. They see each other's changes immediately.
3. **Call the functions that set attributes.** Signals are frozen meanwhile, so all of these see the same values. What they change takes effect at the end.

Computed signals are pulled: reading one checks whether what it was computed from has changed. They are therefore never out of date, and there is nothing to unsubscribe from.

## Isolation and the watchdog

- The script thread is separate from the engine thread. The engine never blocks on it.
- Per-frame callbacks have a **time budget** (default 5 ms in total). If three of the last 64 frames took longer, there is a warning in the log, at most every ten seconds, that names the function that took the most. The first frame after a load is exempt, because V8 has not optimised the code yet. The status bar shows the average.
- If loading takes more than **5 s**, the script is terminated and counts as failed to load. What counts is the time that the script thread computes or waits for something, such as `Atomics.wait`, not the time it waits for its turn while the machine is busy, which is not the script's doing. Whatever happens, it is terminated after a minute.
- If a single call exceeds a **hard limit** (250 ms), the watchdog calls `terminate_execution`. The function is not called again and what it sets keeps its value, while everything else carries on. This applies to handlers too ([ADR-0016](../adr/0016-per-frame-functions.md)).
- If that does not stop it, the script counts as stopped. Everything keeps its value meanwhile, and a new isolate is started without waiting for the old one ([ADR-0017](../adr/0017-restarting-scripts.md)).
- Near its **heap limit** (256 MB), the script is stopped in the same way. Typed arrays have a limit of their own, also 256 MB. As there are still ways around both, the script is also stopped if the app grows by more than 1 GB while it runs.

## SDK ↔ engine protocol

The SDK's JS side never touches engine memory. It sends:

- **Graph declarations** (serde-serialised structs) at load and commit.
- **Value updates** for script-evaluated sources, batched once per frame.
- **Commands** (`wave.start()`, `song1.go()`, `transport.seek()`).

It receives:

- **Signal updates** (control values, inputs, transport, tempo) delivered before callbacks run each frame.
- **Events** (button press, MIDI note, `at()` triggers, beats).
