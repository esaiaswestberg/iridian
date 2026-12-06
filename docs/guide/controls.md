# Control surfaces

Surfaces and their controls are **declared in code**. The UI renders them and lets you operate them. You cannot add or move controls by dragging in the UI. Change the code instead; with hot reload the change shows up as soon as you save.

## Surfaces

```ts
import { surface } from '@iridian/sdk'

const main = surface('Main', { grid: [12, 8] })      // 12 columns × 8 rows
const fx   = surface('Effects', { grid: [8, 4], color: '#7a3cff' })
```

Surfaces appear as tabs in the Surfaces panel, in declaration order.

## Controls

Every control takes a label and options with `at: [col, row]` (0-based) and an optional `size: [cols, rows]`. Overlapping controls are an error.

```ts
const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
const speed  = main.fader('Speed',  { at: [1, 0], size: [1, 4], range: [60, 180], default: 120, unit: 'BPM' })

const strobe = main.button('Strobe', { at: [2, 0], mode: 'flash' })    // true while held
const blind  = main.button('Blinder', { at: [3, 0], mode: 'toggle' })  // flips on press
const next   = main.button('GO', { at: [4, 0], mode: 'trigger' })      // event only

const pos    = main.xy('Position', { at: [5, 0], size: [2, 2], x: [-180, 180], y: [-90, 90] })
const fine   = main.encoder('Zoom', { at: [7, 0], range: [5, 50], step: 0.5 })
const tint   = main.colorPicker('Tint', { at: [8, 0], size: [2, 2] })
const pick   = main.select('Gobo', { at: [10, 0], options: ['open', 'dots', 'breakup'] })
main.label('Washes', { at: [0, 4] })
```

| Control | `.value` type | Default range |
|---|---|---|
| `fader` | number | `0..1` |
| `encoder` | number | `0..1`, unbounded if `range: null` |
| `button` (flash/toggle) | boolean | |
| `button` (trigger) | none (events only) | |
| `xy` | `{ x, y }` | `0..1` each |
| `colorPicker` | `Color` | |
| `select` | one of `options` | |

## Reactive values

Every control is a **signal**. Read `.value` inside a function and Iridian re-evaluates the function whenever the value changes (or every frame, when used as an attribute source):

```ts
washes.dimmer.set(() => master.value)
chase.bpm = speed                 // pass the signal itself
spots.pan.set(() => pos.value.x)
spots.tilt.set(() => pos.value.y)
```

Derive signals:

```ts
import { computed } from '@iridian/sdk'
const half = computed(() => master.value * 0.5)
```

Events:

```ts
strobe.onPress(() => ...)
strobe.onRelease(() => ...)
master.onChange((v, prev) => ...)
```

Controls can also be set from code, e.g. `master.value = 0`, and the UI updates to match.

## Binding external inputs

```ts
import { midi, osc } from '@iridian/sdk'

midi('APC40').cc(1, 48).bind(master)                  // channel 1, CC 48
midi('APC40').note(1, 53).bind(strobe, { feedback: true })   // light the pad's LED
osc('/main/master').bind(master)
```

See [Inputs](inputs.md).

## Persistence

Control values persist across restarts by default (see [Project structure](project-structure.md#state-persistence)). Use `persist: false` for controls that should always start at `default`, such as a blinder button.
