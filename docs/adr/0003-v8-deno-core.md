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
