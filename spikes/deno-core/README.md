# Spike: V8 via deno_core

The prototype behind the findings in [ADR-0003](../../docs/adr/0003-v8-deno-core.md) ([#4](https://github.com/esaiaswestberg/iridian/issues/4)). It is not production code, and it sits outside the main Cargo workspace so that V8 does not slow down normal builds.

```sh
cd spikes/deno-core
cargo run --release --bin spike-deno-core -- frames 60
```

| Command | Measures |
|---|---|
| `baseline` | The 44 Hz loop alone, with no V8 |
| `frames [seconds]` | 1,000 callbacks per frame, four ways |
| `reload` | Reloading a 50-module project |
| `watchdog` | Terminating a hung script and rebuilding |
| `cases` | Hostile scripts against the 250 ms watchdog |
| `heap` | The same scripts against the heap limit |
| `swap` | Replacing a runtime on the same thread (crashes, as expected) |
