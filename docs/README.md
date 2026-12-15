# Iridian documentation

These documents describe Iridian 1.0. The user guide's code samples are checked in CI, and the [API reference](https://esaiaswestberg.github.io/iridian/) is made from the SDK's typings. Where a document and the app disagree, [open an issue](https://github.com/esaiaswestberg/iridian/issues).

## Start here

| Document | For |
|---|---|
| [Vision](vision.md) | What Iridian is, who it is for, and what it is not |
| [Concepts & glossary](concepts.md) | The vocabulary used throughout the docs and the API |
| [Lighting primer](guide/lighting-primer.md) | For developers new to DMX lighting |
| [Code primer](guide/code-primer.md) | For lighting designers new to TypeScript |

## User guide

| Document | Covers |
|---|---|
| [Getting started](guide/getting-started.md) | Creating a project and lighting your first fixture |
| [Project structure](guide/project-structure.md) | The project folder, the manifest, and the state file |
| [Fixtures](guide/fixtures.md) | Patching, attributes, position and rotation, raw channels |
| [Groups & selection](guide/groups.md) | Static groups, queries, spatial ordering |
| [Control surfaces](guide/controls.md) | Surfaces, faders, buttons, reactive values, persistence |
| [Effects](guide/effects.md) | Generators, operators, tempo, layering |
| [Cue stacks](guide/cues.md) | Cue lists, crossfades, tracking |
| [Time & timeline](guide/timeline.md) | Timecode, `at()`, audio tracks, the timeline view |
| [Inputs](guide/inputs.md) | MIDI, OSC, Ableton Link, audio analysis |
| [Stage & visualizer](guide/stage.md) | Stage geometry, venue models, the 3D view |
| [Outputs & devices](guide/outputs.md) | Art-Net, sACN, USB-DMX, RDM |
| [Show Lock](guide/show-lock.md) | Programming mode compared with performance mode |
| [Fixture libraries](guide/fixture-libraries.md) | OFL, GDTF, QLC+, Iridian packages |
| [AI assistants](guide/ai-assistants.md) | Letting Claude Code, Claude Desktop and other MCP clients program the open project |

## Architecture

| Document | Covers |
|---|---|
| [Overview](architecture/overview.md) | Processes, threads, crates, data flow |
| [Engine](architecture/engine.md) | The frame loop, universes, and the merge model |
| [Scripting runtime](architecture/scripting-runtime.md) | Embedding V8, the script lifecycle, hot reload, the watchdog |
| [Fixture model](architecture/fixture-model.md) | Definitions, attributes, channel mapping, the colour system |
| [I/O](architecture/io.md) | Output drivers, input drivers, timecode, clocks |
| [Visualizer](architecture/visualizer.md) | The 3D scene, beam rendering, the data path |
| [App & UI](architecture/app.md) | Tauri shell, frontend, IPC |
| [Repository layout](architecture/repo-layout.md) | The monorepo structure |
| [Releasing](releasing.md) | Building, signing and publishing a release |
| [Runners of our own](runners.md) | Where CI and the release run, and setting up the Mac they run on |

## Decisions

Architecture Decision Records live in [`adr/`](adr/). Start from [the template](adr/0000-template.md).

## Planning

Planning happens in GitHub, not in these docs:

- [Milestones](https://github.com/esaiaswestberg/iridian/milestones), each with a pinned **tracking issue** that links every issue in it.
- Labels: `area:*`, `type:*`, `size:*`. See [CONTRIBUTING.md](../CONTRIBUTING.md).
