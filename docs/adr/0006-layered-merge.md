# ADR-0006: Layered merge with priorities and blend modes

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Cue stacks, effects, controls, the programmer and timeline events can all target the same attribute. Classic HTP/LTP alone does not express masters, additive effects, or overrides cleanly.

## Decision

Every source writes into a **layer** with a priority, a level and a blend mode (`htp`, `ltp`, `override`, `add`, `multiply`). Layers are merged per attribute, from low to high priority. By default `dimmer` uses HTP and everything else LTP. The programmer is a built-in layer at priority 100.

## Consequences

- Predictable, documented merging that console users recognise.
- The engine must track per-source activity for release and fade-out.
