# Cue stacks

A cue stack is the classic console model: an ordered list of looks that you step through with GO, with crossfades between them. In Iridian cue stacks are written in code and run on a layer like everything else.

<!--
```ts
import { effect, fixture, group, onChange, sine, surface } from '@iridian-dmx/sdk'
import { MovingSpot, MovingWash } from '@iridian-dmx/fixtures-generic'

const washes = group('washes', [fixture(MovingWash, { id: 'wash1', patch: '1.1', mode: '11ch' })])
const spots = group('spots', [fixture(MovingSpot, { id: 'spot1', patch: '1.101', mode: '10ch' })])
const wave = effect('Wave', { target: washes, attributes: { dimmer: sine() } })
const main = surface('Main')
const goButton = main.button('Go', { at: [0, 0], mode: 'trigger' })
const backButton = main.button('Back', { at: [1, 0], mode: 'trigger' })
const master = main.fader('Master', { at: [2, 0] })
```
-->

```ts
import { cueStack, cue } from '@iridian-dmx/sdk'

export const song1 = cueStack('Song 1', {
  layer: 'cues',
  tracking: true,
  cues: [
    cue('Intro', { fade: 2 }, () => {
      washes.dimmer.set(0.4)
      washes.color.set('blue')
    }),
    cue('Verse', { fade: 1 }, () => {
      washes.dimmer.set(0.8)
      spots.dimmer.set(1)
      spots.pan.set(-30)
    }),
    cue('Chorus', { fade: 0.5 }, () => {
      washes.color.set('red')
      wave.start()                 // cues can start/stop effects
    }),
    cue('Out', { fade: 4, release: true }),   // fades everything in this stack out
  ],
})

goButton.onPress(() => song1.go())
backButton.onPress(() => song1.back())
song1.goTo('Chorus')
song1.release(2)
```

## Semantics

- The function inside a `cue()` is **declarative**. It is called once, when all of your code has loaded, to capture the attribute values it sets. Everything else that it changes or sends, like `wave.start()`, setting a signal or a control, or a MIDI message, is recorded as an **action** and happens on GO. `goTo()` leaves out the actions of the cues in between.
- **Tracking:** with `tracking: true`, a value persists until a later cue changes it. With `false`, each cue is a complete state and anything not set is released. `washes.dimmer.release()` in a cue releases what earlier ones have set, and so does `release: true` for everything.
- **GO** goes to the next cue. It does nothing at the last one, unless that has `release: true`: then it starts over. **BACK** goes to the previous cue, in the time that its own `fade` says.
- **Fades:** A fade starts from whatever there is, even in the middle of another. What a cue does not change finishes its own fade. `fade` applies to every attribute, and per-attribute overrides are possible: `{ fade: 2, fades: { color: 0.5 } }`. `delay` waits before the fade begins.
- **Follow:** `{ follow: 3 }` automatically goes to the next cue 3 s after this one completes, which is when all of its fades are done. `{ follow: 'beat' }` goes on the next beat of the [tempo](effects.md#tempo).
- Values can be signals or generators: `washes.dimmer.set(() => master.value)` inside a cue is allowed.

- **Layers:** everything that a cue sets is in the layer of its stack. If several stacks in a layer set the same attribute, the one that was started last is on top.

Iridian runs cue stacks, so fades carry on if your code hangs. When you save, a stack with the same name stays at the cue with the same name, and fades carry on. If that cue is gone, it stays at the same place in the list. `go()` and `goTo()` **while the code loads** only count if the stack is new.

`song1.current` is the name of the cue that it is at, or `null`. You can use it like a signal:

```ts
onChange(() => song1.current, (name) => console.log(name))
```

## UI

Each cue stack shows in the Playback panel with its current and next cue, fade progress, and GO/BACK. Cue stacks can also be placed on a surface:

```ts
main.cueStack(song1, { at: [0, 6], size: [4, 2], key: 'Space' })   // the key is for GO
```

Click a cue to go to it.
