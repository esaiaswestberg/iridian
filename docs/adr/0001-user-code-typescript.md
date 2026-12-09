# ADR-0001: User code is written in TypeScript

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Shows, fixtures, controls and effects are authored as code. The language must be approachable for lighting designers, have strong editor tooling (autocomplete for fixture attributes), and be embeddable in a real-time engine. Lua, Python and a custom DSL were also considered.

## Decision

User code is **TypeScript**, executed as ES modules. The SDK is published as typed `@iridian-dmx/sdk` (its scope is chosen in [ADR-0025](0025-npm-scope.md)). Fixture libraries are distributed as TypeScript/npm packages.

## Consequences

- Excellent editor support (Monaco in-app, VS Code outside) and typed fixture attributes.
- Needs a JS engine embedded in Rust (see [ADR-0003](0003-v8-deno-core.md)) and a transpile step.
- Type-checking runs in a separate language-service process.
