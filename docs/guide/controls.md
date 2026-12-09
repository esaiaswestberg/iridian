# Control surfaces

Surfaces and their controls are **declared in code**. The UI renders them and lets you operate them. You cannot add or move controls by dragging in the UI. Change the code instead; with hot reload the change shows up as soon as you save.

<!--
```ts
import { fixture, group } from '@iridian-dmx/sdk'
import { MovingSpot, MovingWash } from '@iridian-dmx/fixtures-generic'

const washes = group('washes', [fixture(MovingWash, { id: 'wash1', patch: '1.1', mode: '11ch' })])
const spots = group('spots', [fixture(MovingSpot, { id: 'spot1', patch: '1.101', mode: '10ch' })])
```
-->

## Surfaces

```ts
import { surface } from '@iridian-dmx/sdk'

const main = surface('Main', { grid: [12, 8] })      // 12 columns × 8 rows
const fx   = surface('Effects', { grid: [8, 4], color: '#7a3cff' })
```

Surfaces appear as tabs in the Surfaces panel, in declaration order. Without a `grid`, a surface has 12 columns and 8 rows. `color` is that of the tab and its controls.

## Controls

Every control takes a label and options with `at: [col, row]` (0-based) and an optional `size: [cols, rows]`. Controls that overlap or do not fit on the grid are errors, and the last version that worked keeps running.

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

Faders and encoders take a `range`, a `default` (the lowest value if there is none), a `unit` to show, and a `step` that the UI and bindings round to. A fader that is wider than it is tall is horizontal. In the UI:

- Drag, scroll or use the arrow keys to move a control. Several can be moved at once on a touch screen.
- Hold shift while dragging for small changes.
- Double-click for the default.

A `flash` button is on while it is held, and is what you get without a `mode`. A `toggle` button turns on or off whenever it is pressed. A `trigger` button has no value. All of them have `onPress` and `onRelease`, and code can press them with `press()` and `release()`.

Give a control a `key` to operate it from the keyboard:

```ts
main.button('Strobe', { at: [2, 1], key: 'q' })
main.button('Next', { at: [3, 1], mode: 'trigger', key: 'Space' })
```

Names are those of [`KeyboardEvent.key`](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/key/Keyboard_API_key_values), and `Space`. The key presses a button, for as long as it is held. It goes to the next option of a `select`, and focuses other controls, so that the arrow keys move them. Keys work whichever panel is in front, except while you type.

An `xy` area starts in the middle unless it has a `default`. A `colorPicker` starts with white; choose a colour by its hue, from left to right, and how strong it is, from bottom to top. It can be set to anything that a fixture's colour can. The types know the options of a `select`, so comparing it to something that is not an option is an error.

## Reactive values

Every control is a **signal**: a value that changes over time. Use signals where you would use a value, or read `.value` inside a function:

```ts
washes.dimmer.set(master)              // pass the signal itself
spots.pan.set(() => pos.value.x)       // called in every frame
spots.tilt.set(() => pos.value.y)
```

[Effects](effects.md) and layers take signals as well, and buttons can run effects:

```ts
import { effect, sine } from '@iridian-dmx/sdk'

const chase = effect('Chase', { target: washes, attributes: { dimmer: sine().fan() } })
chase.bpm = speed
strobe.bind(chase)                     // runs while the button is held
```

Make signals of your own, or derive them from others:

```ts
import { computed, signal } from '@iridian-dmx/sdk'

const song = signal(1)
song.value += 1
const half = computed(() => master.value * 0.5)   // follows master
```

A computed signal only depends on the signals that it reads, so don't use the time or random numbers in it. Use them in functions that set attributes instead.

Call a function when something changes:

```ts
import { onChange } from '@iridian-dmx/sdk'

master.onChange((value, previous) => console.log(previous, value))
onChange(() => master.value > 0.5, (loud) => console.log(loud))   // anything made of signals
strobe.onPress(() => console.log('pressed'))
strobe.onRelease(() => console.log('released'))
```

`onChange` returns a function that stops it.

All functions that set attributes see the same values during a frame. If one of them changes a signal, the others notice in the next frame. Handlers such as those of `onChange` run before that, and see each other's changes at once.

Controls can also be set from code, e.g. `master.value = 0`, and the UI updates to match.

## Binding external inputs

```ts
import { midi, osc } from '@iridian-dmx/sdk'

midi('APC40').cc(1, 48).bind(master)                  // channel 1, CC 48
midi('APC40').note(1, 53).bind(strobe, { feedback: true })   // light the pad's LED
osc('/main/master').bind(master)
```

See [Inputs](inputs.md).

## Persistence

Control values persist across restarts by default (see [Project structure](project-structure.md#state-persistence)). Use `persist: false` for controls that should always start at `default`, such as a blinder button.
