# Effects

Iridian has two playback models that work together:

- **Generators and effects:** functions of time and beat, composed with operators. Covered on this page.
- **Cue stacks:** classic stored looks with crossfades. See [Cue stacks](cues.md).

Both write into **layers**, which the engine merges every frame. [club-show](https://github.com/esaiaswestberg/iridian/tree/main/examples/club-show) is an example of all of it.

<!--
```ts
import { fixture, gen, group, surface } from '@iridian-dmx/sdk'
import { ledBar, MovingWash } from '@iridian-dmx/fixtures-generic'

const washes = group('washes', [fixture(MovingWash, { id: 'wash1', patch: '1.1', mode: '11ch' })])
const bars = group('bars', [fixture(ledBar(8), { id: 'bar1', patch: '1.101', mode: 'rgb' })])
const main = surface('Main')
const speed = main.fader('Speed', { at: [0, 0], range: [60, 180] })
const fader = main.fader('Level', { at: [1, 0] })
const master = main.fader('Master', { at: [2, 0] })
const fxButton = main.button('Effect', { at: [3, 0] })
const tapButton = main.button('Tap', { at: [4, 0], mode: 'trigger' })
```
-->

## Generators

A generator produces a value from `(time, beat, index, count)`:

```ts
import { sine, square, saw, ramp, triangle, random, noise, steps } from '@iridian-dmx/sdk'

sine({ bpm: 120 })                         // 0..1, one cycle per beat
sine({ beats: 4, from: 0.2, to: 1 })       // one cycle per 4 beats
square({ bpm: speed, duty: 0.25 })         // bpm can be a signal
steps(['red', 'white', 'blue'], { beats: 1 })
noise({ hz: 0.5 })
```

`from`/`to` can be any attribute value type, including colours (interpolated in OKLCH), degrees and gobo slots (stepped).

| Generator | What it does in a cycle |
|---|---|
| `sine()` | Goes from `from` to `to` and back, smoothly |
| `triangle()` | The same, in straight lines |
| `ramp()` | Goes from `from` to `to`, then starts again |
| `saw()` | Goes from `to` to `from`, then starts again |
| `square()` | Is `to` for the first half, or for as much as `duty` says, then `from` |
| `random()` | Is one random value each cycle, another for every fixture |
| `noise()` | Moves from one random value to the next, differently for every fixture |
| `steps()` | Is each of its values in turn. `beats` is how long each lasts |

A cycle takes a beat unless you give it a number of `beats`, or `hz`, which is cycles per second. With a `bpm`, it follows a tempo of its own instead of the global one. All of these can be signals as well, and so can `from`, `to` and the values of `steps()`.

Write a custom generator as a plain function:

```ts
const pulse = gen(({ beat, index, count }) => (beat + index / count) % 1 < 0.1 ? 1 : 0)
```

## Operators

```ts
sine({ bpm: 120 })
  .fan(washes.leftToRight())     // phase-offset across the group's order
  .offset(0.25)                  // shift phase by 1/4 cycle
  .scale(0.5, 1)                 // remap output range
  .reverse()                     // run backwards
  .every(2)                      // apply to every 2nd fixture, others hold
  .blocks(4)                     // fixtures in blocks of 4 share a phase
```

Using a generator directly as an attribute source:

```ts
washes.dimmer.set(sine({ bpm: 120 }).fan(washes.leftToRight()))
```

`fan()` without an order uses that of whatever is being set. It spreads one cycle across all of it, and `fan(2)` or `fan(order, 2)` spreads two. The order can be one of cells: `bars.dimmer.set(sine().fan(bars.cells()))`. Later fixtures are behind earlier ones, so a wave moves from the first to the last.

Operators apply in the order that you write them. `sine().fan().reverse()` moves the other way, from the last fixture to the first. `ramp().reverse().fan()` still moves from the first to the last, but each fixture fades down instead of up.

## Effects (with a lifecycle)

`effect()` wraps generators so they can be started, stopped, faded and controlled:

```ts
import { effect } from '@iridian-dmx/sdk'

const wave = effect('Wave', {
  target: washes.leftToRight(),
  layer: 'fx',
  attributes: {
    dimmer: sine({ beats: 2 }).fan(),
    color: steps(['red', 'blue'], { beats: 4 }),
  },
  fadeIn: 1,        // seconds
  fadeOut: 2,
  size: 1,          // 0..1 effect amount, can be a signal
  speed: 1,         // tempo multiplier, can be a signal
})

wave.start()
wave.stop()
wave.toggle()
wave.running           // true or false
wave.speed = fader     // size, speed and bpm can be changed, and take signals
fxButton.bind(wave)    // flash/toggle/trigger buttons can drive effects directly
```

The `target` is a fixture, a group or a selection. Its `attributes` can be anything that you could set them to: generators, values, signals and functions. Functions receive the `time` and `beat` of the effect, at its own speed.

A `flash` button runs the effect while it is held. A `toggle` starts and stops it, and also shows whether it is running if something else did. A `trigger` starts it, or stops it if it is running.

If several effects in a layer set the same attribute, the one that was started last is on top. Effects in the same layer are on top of what code sets there.

Iridian runs effects, so they carry on if your code hangs, and when you save it: an effect with the same name keeps running from where it is. Starting an effect **while the code loads**, like `wave.start()` above, only counts if it is a new one, so saving does not start what you have stopped. With `keepRunningOnReload: false`, it stops on every save instead, and then starts if the code says so.

## Tempo

There is one global tempo, `tempo`, which is a signal: its value is in beats per minute. It starts at 120. Generators use it unless they are given their own `bpm`.

```ts
import { tempo } from '@iridian-dmx/sdk'

tempo.bpm = 128                    // or a signal, such as a fader
tapButton.onPress(() => tempo.tap())
tempo.onBeat((b) => console.log(b.beat, b.bar, b.phase))   // b.beat is 1 to tempo.beatsPerBar (4), b.bar counts from 1
tempo.onBar(() => console.log('one'))
tempo.beat                         // how many beats there have been, also in functions: ({ beat }) => ...
```

Iridian keeps the beat, not your code, so it carries on across reloads and does not jump when the tempo changes. A single tap moves the beat to where you tapped. From the second tap, the tempo follows them as well. A tempo that you tap stays until the code sets a different one: saving a file that says `tempo.bpm = 128`, as it did before, does not undo it.

`b.phase` is how much of the beat is over by the time of the frame that the handler runs for. `tempo.beatsPerBar` is 4 unless you set it.

With `tempo.source = 'timeline'`, the tempo is that of the [tempo map](timeline.md#markers-and-tempo-maps).

With `tempo.source = 'midi-clock'`, it follows a [MIDI device](inputs.md#midi-clock), with `'link'` [other apps on the network](inputs.md#ableton-link), and with `'audio'` the [music](inputs.md#audio-analysis). If there is nothing from a source, the tempo stays as it was, and can be set and tapped.

Effects can also have a tempo of their own, e.g. `bpm: speedFader`. At 0, they follow the global one.

## Layers

Every write to an attribute goes into a layer. Layers are merged from lowest to highest priority.

```ts
import { layer } from '@iridian-dmx/sdk'

layer('fx', { blend: 'ltp' })
const strobe = layer('strobe', { priority: 50, blend: 'override' })
const dim = layer('dim', { priority: 90, blend: 'multiply', attributes: ['dimmer'] })
```

These layers always exist. `layer()` can change the first three:

| Layer | Priority | What goes there |
|---|---|---|
| `base` | 0 | Whatever does not say otherwise |
| `cues` | 5 | Cue stacks |
| `fx` | 10 | Effects |
| `programmer` | 100 | What is set by hand |

Set something in another layer by naming it, and release it when it is no longer needed:

```ts
washes.dimmer.set(1, { layer: strobe })
washes.dimmer.set(0.5, { layer: 'dim' })
washes.dimmer.release({ layer: strobe, fade: 2 })     // fades to what is below, in seconds
strobe.release()                                      // everything in it
```

| Blend | Behaviour |
|---|---|
| `htp` | Highest value wins (numbers, other values replace lower ones) |
| `ltp` | This layer's value replaces lower ones where it is *active* |
| `override` | Like `ltp`, but also keeps `htp` layers above from raising it |
| `add` | Added to the value below, then clamped |
| `multiply` | Scales the value below (useful for masters) |

Default blend modes per attribute are **HTP for `dimmer`** and **LTP for everything else**, matching console conventions. So an effect on a dimmer that is already at full does nothing, unless its layer has `blend: 'ltp'`. A layer only affects attributes it currently writes, so a stopped effect releases its values.

What cannot be added or multiplied, such as a gobo, is replaced. Raw channels are not part of any layer, and win over all of them.

Layers have their own `level` (`0..1`, can be a signal) for fading the whole layer in or out:

```ts
dim.level = fader
```

The **grand master** scales every fixture's dimmer, after all layers. Raw channels are not dimmed by it, but blackout sets them to 0 too:

```ts
import { output } from '@iridian-dmx/sdk'

output.grandMaster = master
```
