# Cue stacks

A cue stack is the classic console model: an ordered list of looks that you step through with GO, with crossfades between them. In Iridian cue stacks are written in code and run on a layer like everything else.

```ts
import { cueStack, cue } from '@iridian/sdk'

export const song1 = cueStack('Song 1', {
  layer: 'cues',
  tracking: true,
  cues: [
    cue('Intro', { fade: 2 }, () => {
      washes.dimmer.set(0.4)
      washes.color.set('deep-blue')
    }),
    cue('Verse', { fade: 1, delay: 0 }, () => {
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

- The function inside a `cue()` is **declarative**. It is evaluated once when the cue is recorded (at load) to capture the attribute values it sets. Side effects like `wave.start()` are recorded as **actions** and run on GO.
- **Tracking:** with `tracking: true`, a value persists until a later cue changes it. With `false`, each cue is a complete state and anything not set is released.
- **Fades:** `fade` applies to every attribute, and per-attribute overrides are possible: `{ fade: 2, fades: { color: 0.5 } }`. `delay` waits before the fade begins.
- **Follow:** `{ follow: 3 }` automatically goes to the next cue 3 s after this one completes. `{ follow: 'beat' }` goes on the next beat.
- Values can be signals or generators: `washes.dimmer.set(() => master.value)` inside a cue is allowed.

## UI

Each cue stack shows in the Playback panel with its current and next cue, fade progress, and GO/BACK. Cue stacks can also be placed on a surface:

```ts
main.cueStack(song1, { at: [0, 6], size: [4, 2] })
```
