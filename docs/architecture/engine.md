# Engine

## Frame loop

- Runs at `frameRate` (default **44 Hz**, configurable 1–200 Hz) on a dedicated thread with macOS time-constraint scheduling.
- Uses a monotonic clock. Ticks are scheduled against absolute deadlines, so jitter does not accumulate. A frame that starts more than a tenth of a period late counts as late, and late frames are reported in the status bar. After a stall of a whole period or more, the missed frames are skipped rather than run in a burst.
- A panic in one frame is counted, and the loop carries on.
- Each frame is evaluated at a precise show time `t` and beat position `b`, so generators are deterministic for a given `(t, b)`.

### Measured timing

How late frames start at 44 Hz, where a period is 22.7 ms. Measured for [#11](https://github.com/esaiaswestberg/iridian/issues/11) on an M5 MacBook Air with 10 cores, on battery, for 60 s per row:

| Thread | Other load | p50 | p99 | Max | Late frames |
|---|---|---|---|---|---|
| Ordinary | None | 4.0 ms | 5.0 ms | 15.2 ms | 1,835 of 2,640 |
| **Real-time** | None | 0.02 ms | 0.04 ms | 0.09 ms | **0 of 2,640** |
| Ordinary | 20 busy threads | 4.3 ms | 14.7 ms | 79.8 ms | 2,174 of 2,640 |
| **Real-time** | 20 busy threads | 0.003 ms | 0.006 ms | 0.015 ms | **0 of 2,640** |

This settles the timing question that [ADR-0003](../adr/0003-v8-deno-core.md#engine-timing) left open. Repeat it with `cargo run --release -p iridian-engine --example jitter -- 60`.

## Universes

- Universes are stored sparsely in a map keyed by universe number. Memory is only allocated for universes that are patched or written to.
- A universe that has been used stays in use until the project closes. If the code stops patching it, it goes to zero, because otherwise its fixtures would hold their last look.
- A frame produces an immutable `Arc<[u8; 512]>` per dirty universe. Unchanged universes share theirs with the previous frame. Output threads receive only the universes they are configured for.
- Target scale: **256+ universes** at 44 Hz on an Apple Silicon laptop, with headroom.

### Scale

[`benchmarks/256-universes`](../../benchmarks/256-universes/) fills 256 universes with 13,760 fixtures, all of which move, change colour or sparkle, under a running cue stack. Its output goes to 127.0.0.1. `iridian-show`'s example `run` opens a project like the app does and says how long the engine takes for each frame. The example `sacn_receiver` says what arrives, and how evenly:

```sh
cargo run --release -p iridian-io-dmx --example sacn_receiver -- 60
cargo run --release -p iridian-show --example run -- benchmarks/256-universes 50
```

In CI, [`scripts/benchmark.js`](../../scripts/benchmark.js) counts the instructions that the engine needs to load the same show and to compute a frame of it. Unlike the time it takes, that hardly varies, so CI can fail if it goes up by more than 5 %. If that is worth it, update `benchmarks/engine.json` to what the job printed.

Things that keep it fast:

- Whatever a frame needs to look up is found when the show is loaded, such as which values are for which attribute, so a frame only goes through lists.
- The script only publishes what has been set since the code was loaded. The rest is a part of the show.
- The last frame's memory is used again.

## Attribute values

Internally all attributes are `f32`-based value types:

| Kind | Representation |
|---|---|
| Scalar (`dimmer`, `zoom`, ...) | `f32` in the attribute's natural unit |
| Angle (`pan`, `tilt`) | `f32` degrees |
| Color | Linear-light RGB plus optional emitter targets (such as a level for UV), interpolated in OKLCH |
| Strobe (`strobe`) | Hz, open or closed |
| Discrete (`gobo`, wheel slots) | Slot index, plus an optional continuous parameter (e.g. shake speed) |
| Action (`control`) | Edge-triggered command |

## Layers and merge

```
for each fixture attribute:
  value = none
  for layer in layers sorted by priority ascending:
    if layer writes attribute for this fixture:
      v = layer.evaluate(fixture, attribute, t, b)
      value = blend(layer.blend, value or initial, v, layer.level)
  output[fixture][attribute] = value
```

`initial` is what the attribute is if nothing sets it: a dimmer is dark, a colour is white, and a head points straight ahead.

- **HTP** is only defined for scalars. For other kinds an `htp` layer falls back to `ltp`.
- **Layer level:** for HTP and scalar blends the contribution is scaled. For LTP the result is interpolated from the value below toward the layer's value.
- **Override** also marks the value, so that HTP layers above leave it alone. An LTP layer above replaces it, and the mark.
- **Release:** when a source stops writing (effect stopped, cue released), it may fade out. During the fade the layer interpolates toward "not writing", i.e. toward the value below.
- The **programmer** layer is built in at priority 100, LTP, and is cleared with "Clear programmer".
- A **grand master** is applied after the merge, to dimmer-class attributes only. If a fixture has both a dimmer of its own and cells with dimmers, it is applied to the former.
- **Blackout** comes last and sets every channel to zero, whatever wrote it, so that it can be relied on when something is wrong.

The level of a layer and the like are **parameters**. The script computes them in every frame, and publishes them along with its values.

## Native generators

The script layer describes each of the SDK's generators to the engine once: its shape, its clock, what operators do to its phase and its range, and the values that it goes between, which are those of one attribute. Setting a target to a generator then only takes its number and the target's place in the group. The engine evaluates it in every frame at `(t, b, index, count)`, so it carries on if the script is busy or stuck.

As long as its speed is fixed, where a generator is in its cycle only depends on the time or the beat. It does not matter when it was started, so it does not jump when the code is loaded again.

Signals that generators use (e.g. `bpm: speedFader`) become **slots**. These are parameters, which the engine reads in every frame. A generator whose speed is a signal has the engine count its cycles instead. It is recognised across reloads by the first target that it sets.

Only custom `gen(fn)` generators and `() => ...` callbacks run in JS.

## Cue stacks

A cue stack is a state machine on the engine thread. Each cue stores recorded attribute values plus actions. GO computes a per-attribute crossfade from the current output of the stack to the target, with `fade`/`delay`/per-attribute timing. Attributes that stay with the cue that they already come from are not affected. Tracking state is computed when the code loads, as the position of a value for each attribute, so cues can have generators, signals and functions as well.

Actions that the engine can do by itself (effects, the tempo and other stacks) happen on its thread. The script does the rest when it sees that the stack has gone to a cue.

## Transport and scheduling

- The transport keeps `position` from its clock source, on the engine's thread, so it carries on whatever the code does. Like effects and cues, it is not affected by loading the code again.
- External timecode comes as samples: at this time, the position was that. A filter (PLL-style smoothing) removes jitter from them, and finds out how fast the timecode runs. A sample that is more than 1.5 frames off does not count unless the next one agrees with it. Then the transport jumps. Small corrections never take it backwards.
- If there are no samples, it freewheels for as long as the code says, at the speed it had, and then holds.
- `at()` events are sorted in an interval index. Each frame the engine finds events in `(prev_t, t]` and dispatches them, either natively (cue GO, effect start/stop) or as callbacks to the script thread.
- On **seek**, the engine computes the chase state: the last cue position per stack, active `between()` ranges, and effects started and not yet stopped ([ADR-0019](../adr/0019-timeline-in-the-engine.md)).
- Timecode only says where it is once it has been running for a moment. Events of the last 0.2 s before that happen anyway, so one right at the start is not missed.

## Determinism and testing

The engine can run **offline**: feed scripted inputs and a fake clock, then record output frames. This drives snapshot tests ("this show at t = 12.0 produces these universes") and benchmarks.

```sh
iridian run my-show --offline --until 10s --record out.bin
```

This prints what changes and when, and `--record` also writes every frame to a file. The file starts with `IRIDREC1` and the frame rate (`f64`). Each frame is its number (`u64`), its time in nanoseconds (`u64`), how many universes changed (`u32`), and for each of those its number (`u32`) and 512 values. Everything is little-endian.

CI runs the [examples](../../examples/) this way and compares the result with snapshots in `crates/iridian-cli/tests/snapshots`.
