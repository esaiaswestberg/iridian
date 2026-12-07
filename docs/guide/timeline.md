# Time & timeline

## Transport

The show has one **transport**: a time position plus a play state. Its **clock source** decides where time comes from.

```ts
import { transport } from '@iridian/sdk'

transport.source = 'internal'   // 'internal' | 'audio' | 'mtc' | 'ltc' | 'artnet-tc'
transport.frameRate = 25        // 24 | 25 | '29.97df' | 30, used for display and timecode parsing
transport.position              // signal, seconds
transport.timecode              // signal, 'HH:MM:SS:FF'
transport.playing               // signal
transport.play(); transport.pause(); transport.seek('00:01:00:00')
```

With external timecode (MTC, LTC or Art-Net) the transport follows the incoming signal, and play, pause and seek do nothing. When timecode drops out, Iridian freewheels for `transport.freewheel` seconds (1 by default), then holds.

The transport carries on when you save. `play()`, `pause()` and `seek()` **while the code loads** only count when the project has just been opened, and a source that was changed later stays until the code says a different one. The frame rate can only be set while the code loads.

## Audio tracks

Iridian can play audio itself and use it as the clock:

```ts
import { track } from '@iridian/sdk'

const song = track('assets/song1.wav', { start: '00:00:00:00', output: 'Built-in Output' })
transport.source = 'audio'
```

Several tracks can be placed one after another on the timeline. Their waveforms appear in the timeline view.

## Scheduling with `at()`

```ts
import { at, between } from '@iridian/sdk'

at('00:00:12:00', () => song1.go())
at('00:00:30:10', () => wave.start())
between('00:01:00:00', '00:01:30:00', () => {
  // active only while the transport is inside this range;
  // values set here are released when it leaves
  strobes.strobe.set(10)
})
at(transport.markers.chorus, () => ...)
```

- Events fire when the transport **crosses** them while playing. On a **seek**, Iridian chases: it replays the state the show would be in at the new position (cue stacks jump to the correct cue, `between()` blocks activate). You can opt out per event with `{ chase: false }`.
- Times can be timecode strings, seconds (`at(12.5, ...)`), or beats when a tempo map is declared (`at({ bar: 17 }, ...)`).

## Markers and tempo maps

```ts
transport.marker('chorus', '00:00:58:00')
transport.tempoMap([{ at: 0, bpm: 128 }, { at: '00:02:10:00', bpm: 140 }])
```

When `tempo.source = 'timeline'`, the tempo map drives `tempo`.

## Timeline view

The timeline panel is **read-only** in v1. It shows:

- the transport position and timecode,
- audio track waveforms,
- `at()` events and `between()` ranges as markers and bars, labelled with the source file and line (click to jump to the code),
- markers and tempo map.

Editing on the timeline (dragging events, which would rewrite code) is planned after v1.
