# Contributing to Iridian

Iridian is in early development. The most useful contributions right now are comments on the [docs](docs/) and on [issues](https://github.com/esaiaswestberg/iridian/issues).

## How planning works

- **Docs** (`docs/`) describe *what* Iridian is and *how* it is designed. They are a specification written ahead of the code.
- **GitHub issues** track *work*. Each issue is small, does one thing, and has acceptance criteria.
- **Milestones** group issues into vertical slices toward v1. Each milestone has:
  - a native GitHub Milestone, for filtering and the progress bar, and
  - a pinned **tracking issue** (label `type:milestone`) with a task list linking every issue in the milestone, plus its goal and exit criteria.

### Milestones

| Milestone | Goal |
|---|---|
| M0: Foundations | Repo, CI, app shell, and spikes that de-risk the hard parts |
| M1: First Light | Light a dimmer from TypeScript over Art-Net and sACN |
| M2: Fixtures & Groups | Real fixtures with attributes, groups, USB-DMX |
| M3: Controls & Surfaces | Faders and buttons in code, MIDI and OSC, editor, hot reload, Show Lock |
| M4: Effects & Cues | Layers, generators, effects, tempo, cue stacks, programmer |
| M5: Time & Sync | Transport, timecode, audio playback, Link, audio analysis, timeline view |
| M6: 3D Visualizer | 3D and 2D views with beams, stage geometry, venue models |
| M7: Fixture Libraries & RDM | OFL, GDTF, QLC+, packages, library browser, RDM |
| M8: Show-Ready v1 | Performance, robustness, packaging, docs, examples |
| Future | Post-v1 ideas |

## Labels

| Label | Meaning |
|---|---|
| `type:feature` | New functionality |
| `type:spike` | Time-boxed research. Ends in an ADR or a written conclusion |
| `type:docs` | Documentation |
| `type:chore` | Tooling, CI, refactoring |
| `type:bug` | Something is broken |
| `type:milestone` | Milestone tracking issue |
| `area:*` | `engine`, `scripting`, `sdk`, `fixtures`, `io-dmx`, `io-input`, `time`, `audio`, `ui`, `visualizer`, `project`, `infra`, `docs` |
| `size:S/M/L` | Rough effort: S ≤ 1 day, M ≤ 1 week, L > 1 week (consider splitting) |

## Writing an issue

Use the templates. A feature issue has:

- **Goal:** one or two sentences.
- **Acceptance criteria:** a checklist.
- **Docs:** a link to the relevant doc section.
- **Depends on:** links to blocking issues.

When you add an issue to a milestone, also add it to that milestone's tracking issue.

## Decisions

Significant or hard-to-reverse choices get an [ADR](docs/adr/). Spikes end in one.

## Building

You need [rustup](https://rustup.rs), Node LTS, [pnpm](https://pnpm.io) [cargo-nextest](https://nexte.st) and [CMake](https://cmake.org).

```sh
pnpm install
cargo build
pnpm -r build
```

Run the app with `pnpm tauri dev`, or build it with `pnpm tauri build`.

Before opening a PR:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --no-tests=pass
pnpm typecheck
pnpm lint
```

## Code

- Rust: `cargo fmt`, `cargo clippy -D warnings`, tests with `cargo nextest`.
- TypeScript: strict mode, formatted and linted.
- Commits: imperative mood, referencing issues (`Fixes #12`).
- PRs: one concern per PR, linked to an issue, with docs updated in the same PR if behaviour changes.

## License

By contributing you agree that your contributions are licensed under [GPL-3.0](LICENSE), or MIT for `packages/sdk` and fixture packages. Don't copy GPL code into the MIT packages.
