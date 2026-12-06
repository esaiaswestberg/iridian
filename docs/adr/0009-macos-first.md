# ADR-0009: macOS-only for v1

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

A cross-platform release multiplies the testing effort for USB drivers, audio and real-time scheduling.

## Decision

v1 targets **macOS** (Apple Silicon first, Intel best-effort). Code must avoid needless platform coupling: platform-specific code goes behind traits in the I/O crates.

## Consequences

- A faster path to v1.
- Windows and Linux are tracked in the Future milestone.
