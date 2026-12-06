# ADR-0010: Programming mode and Show Lock

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Live reload is ideal while programming but risky during a show.

## Decision

Two modes. **Programming:** hot reload on save that keeps state, with the last good code kept when loading fails. **Show Lock:** changes are staged and applied only explicitly, after a full type-check and test-load.

## Consequences

- Safe performance without slowing down programming.
- Needs a staged-change UI with a diff.
