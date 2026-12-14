# Architecture overview

## Big picture

```
┌──────────────────────────── Iridian.app (Tauri) ─────────────────────────────┐
│                                                                              │
│  ┌──────────── Web UI (WebView) ────────────┐                                │
│  │ Surfaces · Editor (Monaco) · 3D view     │◄── state snapshots / events ──┐│
│  │ Timeline · Programmer · DMX monitor · RDM│─── commands (Tauri IPC) ──┐   ││
│  └──────────────────────────────────────────┘                           │   ││
│                                                                         ▼   ││
│  ┌──────────────────────────── Rust core ───────────────────────────────────┐│
│  │                                                                           ││
│  │  Script thread (V8 via deno_core)       Engine thread (real-time)         ││
│  │  ┌──────────────────────────┐   cmds    ┌─────────────────────────────┐   ││
│  │  │ user TS → show graph      │─────────►│ frame loop @ 44 Hz          │   ││
│  │  │ signals, callbacks, at()  │◄─────────│ layers → merge → universes  │   ││
│  │  └──────────────────────────┘  events   └──────────────┬──────────────┘   ││
│  │         ▲  watchdog                                    │ frames           ││
│  │         │                                              ▼                  ││
│  │  Input threads                               Output threads               ││
│  │  MIDI · OSC · Link · audio · timecode        Art-Net · sACN · USB-DMX     ││
│  └───────────────────────────────────────────────────────────────────────────┘│
└──────────────────────────────────────────────────────────────────────────────┘
```

## Key ideas

1. **The engine owns the output.** A dedicated real-time thread runs the frame loop: evaluate layers, merge them, map attributes to channels, and hand universes to the output threads. It never waits on JavaScript.
2. **Scripts describe, the engine evaluates.** User code runs on the script thread and builds a **show graph**: fixtures, layers, effects (as generator descriptions), bindings and schedules. Pure generator expressions (`sine().fan()`) are compiled to engine-native evaluators, so they run on the engine thread without calling into JS. Arbitrary JS callbacks (`() => master.value * 2`) are evaluated on the script thread once per frame. Their results arrive in the engine through a lock-free channel, and the engine uses the latest value available at frame time.
3. **The last good frame wins.** If the script thread misses a frame (busy, hung, reloading), the engine reuses the previous values from that source. A watchdog terminates runaway scripts (V8 `terminate_execution`) and reports the error.
4. **One source of truth for state.** The engine holds the runtime state (control values, effect states, cue stack positions, transport). The UI and scripts get snapshots and change events.

## Threads

| Thread | Responsibility | Priority |
|---|---|---|
| Engine | Frame loop, merge, attribute→channel mapping | Real-time (macOS time-constraint policy) |
| Output (one per driver) | Serialise and send frames. USB timing | High |
| Script | V8 isolate: module loading, callbacks, signals | Normal |
| Input (one per driver) | MIDI, OSC, Link, timecode, audio capture | High |
| Audio | Playback and analysis (CoreAudio callback) | Real-time |
| UI bridge | Snapshot diffing, Tauri events | Normal |

## Crates

See [Repository layout](repo-layout.md) for the full structure.

| Crate | Purpose |
|---|---|
| `iridian-core` | Show graph types, generators, merge |
| `iridian-engine` | Frame loop, layers, cue stacks, transport, scheduling |
| `iridian-fixtures` | Fixture model, definition schema, attributes, colour, attribute→channel mapping |
| `iridian-import` | OFL, GDTF, QLC+ importers and code generation |
| `iridian-script` | deno_core embedding, SDK ops, module loader, TS transpile, watchdog |
| `iridian-io-dmx` | Art-Net, sACN, USB-DMX drivers, RDM |
| `iridian-io-input` | MIDI, OSC, Ableton Link, timecode (MTC/LTC/Art-Net TC) |
| `iridian-audio` | Playback, LTC decode, analysis |
| `iridian-project` | Manifest, file watching, state persistence |
| `iridian-show` | Runs a project: ties together the engine, the script and the outputs |
| `iridian-mcp` | The MCP server through which AI assistants program the open project, and the `iridian mcp` bridge ([ADR-0027](../adr/0027-mcp-server.md)) |
| `iridian-app` | Tauri commands and event bridge |

TypeScript packages:

| Package | Purpose |
|---|---|
| `@iridian-dmx/sdk` | User-facing API typings, plus the JS side of the runtime |
| `@iridian-dmx/create` | Project scaffolding |
| `@iridian-dmx/fixtures-generic` | Generic dimmer, RGB(W/A), and so on |
| `app/` (private) | The web UI |

## Data flow for one frame

1. Engine tick at `t` (from the transport/clock).
2. Read the latest values from inputs, controls, and script-computed signals.
3. For each layer (low to high priority), evaluate its sources for each targeted fixture attribute: constants, native generators, script values, and cue fades.
4. Merge per attribute with the layer blend modes, and apply layer levels.
5. Map attributes to channels per fixture definition (colour mixing, 16-bit split, range lookup).
6. Apply raw-channel writes and the blackout or grand master.
7. Publish universes to the output threads, and publish a frame snapshot (throttled) to the UI and visualizer.

## Related

- [Engine](engine.md) · [Scripting runtime](scripting-runtime.md) · [Fixture model](fixture-model.md) · [I/O](io.md) · [Visualizer](visualizer.md) · [App & UI](app.md)
