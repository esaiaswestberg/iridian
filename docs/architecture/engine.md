# Engine

## Frame loop

- Runs at `frameRate` (default **44 Hz**, configurable 1–200 Hz) on a dedicated thread with macOS time-constraint scheduling.
- Uses a monotonic clock. Ticks are scheduled against absolute deadlines, so jitter does not accumulate. Late frames are counted and reported in the status bar.
- Each frame is evaluated at a precise show time `t` and beat position `b`, so generators are deterministic for a given `(t, b)`.

## Universes

- Universes are stored sparsely in a map keyed by universe number. Memory is only allocated for universes that are patched or written to.
- A frame produces an immutable `Arc<[u8; 512]>` per dirty universe. Output threads receive only the universes they are configured for.
- Target scale: **256+ universes** at 44 Hz on an Apple Silicon laptop, with headroom. This is tracked by a benchmark in CI.

## Attribute values

Internally all attributes are `f32`-based value types:

| Kind | Representation |
|---|---|
| Scalar (`dimmer`, `zoom`, ...) | `f32` in the attribute's natural unit |
| Angle (`pan`, `tilt`) | `f32` degrees |
| Color | Linear-light RGB plus optional emitter targets, interpolated in OKLCH |
| Discrete (`gobo`, wheel slots) | Slot index, plus an optional continuous parameter (e.g. shake speed) |
| Action (`control`) | Edge-triggered command |

## Layers and merge

```
for each fixture attribute:
  value = attribute.default
  active = false
  for layer in layers sorted by priority ascending:
    if layer writes attribute for this fixture:
      v = layer.evaluate(fixture, attribute, t, b)
      value = blend(layer.blend, value, v, layer.level)
      active = true
  output[fixture][attribute] = value
```

- **HTP** is only defined for scalars. For other kinds an `htp` layer falls back to `ltp`.
- **Layer level:** for HTP and scalar blends the contribution is scaled. For LTP the result is interpolated from the value below toward the layer's value.
- **Release:** when a source stops writing (effect stopped, cue released), it may fade out. During the fade the layer interpolates toward "not writing", i.e. toward the value below.
- The **programmer** layer is built in at priority 100, LTP, and is cleared with "Clear programmer".
- A **grand master** and **blackout** are applied after the merge, to dimmer-class attributes only.

## Native generators

The SDK's generators and operators are serialised by the script layer into a small expression IR and compiled into engine evaluators:

```
Fan(Offset(Sine{ period: Beats(2) }, 0.25), ordering=[...])
```

Signals referenced by generators (e.g. `bpm: speedFader`) become **slots** that the engine reads every frame. Only custom `gen(fn)` generators and `() => ...` callbacks run in JS.

## Cue stacks

A cue stack is a state machine on the engine thread. Each cue stores recorded attribute values plus actions. GO computes a per-attribute crossfade from the current output of the stack to the target, with `fade`/`delay`/per-attribute timing. Tracking state is computed when the code loads.

## Transport and scheduling

- The transport keeps `position` from its clock source. External timecode is filtered (a PLL-style smoothing) to remove jitter.
- `at()` events are sorted in an interval index. Each frame the engine finds events in `(prev_t, t]` and dispatches them, either natively (cue GO, effect start/stop) or as callbacks to the script thread.
- On **seek**, the engine computes the chase state: the last cue position per stack, active `between()` ranges, and effects started and not yet stopped.

## Determinism and testing

The engine can run **offline**: feed scripted inputs and a fake clock, then record output frames. This drives snapshot tests ("this show at t = 12.0 produces these universes") and benchmarks.
