# Architecture Decision Records

Each significant, hard-to-reverse decision gets an ADR. Copy [0000-template.md](0000-template.md), take the next number, and open a PR. Spike issues end with an ADR.

| ADR | Decision |
|---|---|
| [0001](0001-user-code-typescript.md) | User code is written in TypeScript |
| [0002](0002-tauri.md) | App shell: Tauri with a web UI |
| [0003](0003-v8-deno-core.md) | Embed V8 via deno_core for user scripts |
| [0004](0004-rust-core.md) | Core engine in Rust |
| [0005](0005-surfaces-declared-in-code.md) | Control surfaces are declared in code only |
| [0006](0006-layered-merge.md) | Layered merge with priorities and blend modes |
| [0007](0007-gpl-3.md) | License: GPL-3.0, with an MIT SDK |
| [0008](0008-coordinate-system.md) | Stage coordinate system |
| [0009](0009-macos-first.md) | macOS-only for v1 |
| [0010](0010-show-lock.md) | Programming mode and Show Lock |
| [0011](0011-react.md) | Frontend framework: React |
| [0012](0012-webgl2-visualizer.md) | Visualizer: three.js on WebGL2 |
| [0013](0013-typescript-native-sidecar.md) | Type-checking: TypeScript 7 as a native sidecar |
| [0014](0014-native-ltc-decoder.md) | LTC decoding: a native Rust decoder |
| [0015](0015-usb-dmx-drivers.md) | USB-DMX on macOS: `serialport` and `nusb` (provisional) |
| [0016](0016-per-frame-functions.md) | Functions that run every frame never delay the output |
| [0017](0017-restarting-scripts.md) | Scripts that stop by themselves are started again |
| [0018](0018-playback-in-the-engine.md) | The engine plays effects and cues |
| [0019](0019-timeline-in-the-engine.md) | The engine plays the timeline |
| [0020](0020-pan-and-tilt.md) | Pan and tilt turn around a fixture's own axes |
| [0021](0021-shadows.md) | Every beam casts shadows, from one picture of all of them |
| [0022](0022-fixture-models.md) | Models of fixtures are glTF whose parts have names |
| [0023](0023-rdm.md) | RDM shares the line with DMX, and DMX goes first |
| [0024](0024-packaging.md) | One universal app, signed and notarised by a script |
| [0025](0025-npm-scope.md) | npm scope `@iridian-dmx` |
| [0026](0026-own-runners.md) | Our own runners for CI, for the owner's own code, with GitHub's as a fallback |
| [0027](0027-mcp-server.md) | AI assistants program shows through an MCP server in the app |
| [0028](0028-first-party-modules.md) | Large optional features are first-party modules, installed from the settings |
