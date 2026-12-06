# ADR-0004: Core engine in Rust

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

The engine must output DMX at a stable rate without GC pauses, talk to USB and network devices, and scale to 256+ universes.

## Decision

Write the core (engine, I/O, fixture model, importers, scripting host) in **Rust** as a Cargo workspace.

## Consequences

- Predictable timing and no GC in the output path.
- Good crates exist for MIDI, OSC, audio, USB and networking.
- Contributors need Rust for core work. The SDK and UI are TypeScript.
