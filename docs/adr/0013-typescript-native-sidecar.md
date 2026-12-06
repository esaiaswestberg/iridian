# ADR-0013: Type-checking: TypeScript 7 as a native sidecar

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Show code is transpiled without type-checking so that it loads fast. Something else has to check types: for the built-in editor, and for Show Lock, which must not apply code with type errors. Users should not need Node installed.

TypeScript 7's compiler is a native binary with a language server built in.

## Options considered

1. **TypeScript 7 as a sidecar process:** fastest, no Node. Adds a 24 MB binary.
2. **TypeScript 6 on a bundled Node sidecar:** the same idea, but slower, with more memory, and Node to ship as well.
3. **TypeScript 6 in our own V8:** nothing extra to ship. Not prototyped: it would be about as slow as on Node, which uses the same engine, and needs far more memory than a script isolate's 256 MB limit.
4. **Monaco's built-in TypeScript worker:** already in the editor, but it is version 5.9, sees only files that we load into it, and cannot serve Show Lock when the UI is hidden and throttled.

## Findings from the M0 spike

Measured for [#9](https://github.com/esaiaswestberg/iridian/issues/9) on an M5 MacBook Air, with a 50-module show and stand-in SDK typings based on the guide. The prototype is in [`spikes/typecheck`](../../spikes/typecheck/). Errors were planted in the code, and each one was checked to have been found.

| Median time | TypeScript 7, native | TypeScript 6, on Node |
|---|---|---|
| Whole project, from a cold start | 36 ms | 349 ms |
| After an edit, check that file | 3.3 ms | 8.7 ms |
| After an edit, check every file | 42 ms | 107 ms |
| Memory, as a long-running service | 151 MB | 575 MB |

- **Edits outside Iridian**, such as from VS Code, are picked up in about 3 ms when the server is told that a file changed.
- **Completion** on a typed fixture group takes under 3 ms, and offers exactly the attributes that fixture supports.
- **SDK typings** resolve through `paths` in `tsconfig.json`, with nothing installed in the project.
- **Packaging:** the compiler and its library files take 26 MB, and the binary compresses to about 9 MB. It runs alone, with no Node, and is available for Apple Silicon and Intel.

## Decision

Bundle **TypeScript 7's native compiler** with the app.

- **Editor:** Iridian runs it as a language server and relays messages to Monaco, which has a built-in language server client.
- **Show Lock:** Apply runs a fresh check of the whole project. At about 40 ms, there is no need to trust the state of a long-running server.

## Consequences

- The editor, Show Lock and VS Code (if it uses the same TypeScript version) agree on errors.
- TypeScript's own worker in Monaco is turned off.
- The language server reports errors per file rather than for a whole project, so a project-wide error list comes from running the full check after each save.
- The bundled binary must be signed along with the app.
- Monaco's language server client was **not** prototyped. If it falls short, we write the few providers we need ourselves.
- This is separate from the TypeScript used to build Iridian itself, which stays on 6.0 until typescript-eslint supports 7.
