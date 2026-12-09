# Time & timeline

<!--
```ts
import { cue, cueStack, effect, fixture, group, sine } from '@iridian-dmx/sdk'
import { MovingWash } from '@iridian-dmx/fixtures-generic'

const strobes = group('strobes', [fixture(MovingWash, { id: 'wash1', patch: '1.1', mode: '11ch' })])
const song1 = cueStack('Song 1', { cues: [cue('Intro', () => strobes.dimmer.set(1))] })
const wave = effect('Wave', { target: strobes, attributes: { dimmer: sine() } })
```
-->

## Transport

The show has one **transport**: a time position plus a play state. Its **clock source** decides where time comes from.

```ts
import { transport } from '@iridian-dmx/sdk'

transport.source = 'internal'   // 'internal' | 'audio' | 'mtc' | 'ltc' | 'artnet-tc'
transport.frameRate = 25        // 24 | 25 | '29.97df' | 30, used for display and timecode parsing
transport.position              // signal, seconds
transport.timecode              // signal, 'HH:MM:SS:FF'
transport.playing               // signal
transport.play(); transport.pause(); transport.seek('00:01:00:00')
```

With external timecode (MTC, LTC or Art-Net) the transport follows the incoming signal, and play, pause and seek do nothing. When timecode drops out, Iridian freewheels for `transport.freewheel` seconds (1 by default), then holds.

Where timecode comes from:

- `'mtc'`: any MIDI device, or [the one you choose](inputs.md#midi-timecode).
- `'artnet-tc'`: whoever sends Art-Net timecode to this computer, at any of its frame rates. With several, Iridian follows the first, until that is silent for a second. To follow a certain one, say so in `iridian.json`:

  ```json
  "inputs": {
    "timecode": { "artnet": { "from": "192.168.1.20" } }
  }
  ```

  `port` listens on another port than 6454. On another port, `host` listens only on the network with that address, such as `127.0.0.1` for this computer. On 6454, which Art-Net output uses too, `host` is ignored.

- `'ltc'`: an audio input. Unless `iridian.json` says which, it is the first channel of the input that is chosen in the system settings:

  ```json
  "inputs": {
    "timecode": { "ltc": { "device": "Scarlett 2i2 USB", "channel": 2 } }
  }
  ```

  macOS asks whether Iridian may use the microphone, which includes all audio inputs. LTC can only be followed forwards.

The transport carries on when you save. `play()`, `pause()` and `seek()` **while the code loads** only count when the project has just been opened, and a source that was changed later stays until the code says a different one. The frame rate can only be set while the code loads.

## Audio tracks

Iridian can play audio itself and use it as the clock:

```ts
import { track } from '@iridian-dmx/sdk'

track('assets/song1.wav')
track('assets/song2.mp3', { start: '00:04:00:00' })
transport.source = 'audio'
```

Files can be WAV, AIFF, MP3 or FLAC. Several tracks can be placed one after another on the timeline, and those that overlap are heard together. Their waveforms appear in the timeline view.

They are only played while the source of the transport is `'audio'`. The transport is then exactly where the sound is, including the delay of the audio device as far as macOS knows it, and `play()`, `pause()` and `seek()` work as usual. Where there is no track, there is silence, and time goes on.

The audio device is the one chosen in the system settings, unless you name one: `track('assets/song1.wav', { output: 'MacBook Pro Speakers' })`. All tracks have to use the same one. If it is unplugged, the show goes on without sound. When it is back, the sound joins in.

## Scheduling with `at()`

```ts
import { at, between } from '@iridian-dmx/sdk'

at('00:00:12:00', () => song1.go())
at('00:00:30:10', () => wave.start())
between('00:01:00:00', '00:01:30:00', () => {
  // active only while the transport is inside this range;
  // values set here are released when it leaves
  strobes.strobe.set(10)
})
at(transport.markers.chorus, () => song1.go())
```

- Events fire when the transport **crosses** them while playing. On a **seek**, Iridian chases: the show is as if it had been played up to the new position. Cue stacks are at the correct cue, effects that events start or stop run or not, and `between()` blocks activate. You can opt out per event with `{ chase: false }`. Cue stacks and effects that have nothing to do with the timeline are left alone.
- The function of `at()` is also called **once when the code loads**, to find out what it does. Nothing happens then. If it only tells cue stacks, effects, the tempo or the transport what to do, Iridian does that by itself, exactly on time and whatever the code is doing. If it does anything else, such as setting values, reading signals or sending MIDI, your code is called when the event fires, a frame or two later, and what it sets is **not** replayed on a seek. Put looks in cues or in `between()` instead.
- The function of `between()` is only called when the code loads, like that of a cue. What it sets is in the `base` layer, unless it says otherwise. Effects that it starts stop at the end.
- **Release all** releases `between()` blocks as well, until the transport goes somewhere else.
- Saving doesn't make anything fire again.
- Times can be timecode strings, seconds (`at(12.5, ...)`), or beats when a tempo map is declared (`at({ bar: 17 }, ...)`).

## Markers and tempo maps

```ts
transport.marker('chorus', '00:00:58:00')
transport.tempoMap([{ at: 0, bpm: 128 }, { at: '00:02:10:00', bpm: 140 }])
```

A marker can be used before it is made: `at(transport.markers.chorus, ...)`. Markers can be in bars, and tempos can be at markers.

Bar 1 starts at the first tempo of the map, and has `tempo.beatsPerBar` beats, as all others. `{ bar: 17, beat: 3 }` is the third beat of bar 17.

When `tempo.source = 'timeline'`, the tempo map drives `tempo`: beats and bars are those of the timeline while the transport plays, also after a seek. While it doesn't, the beat goes on by itself, at the tempo of where the transport is. Tapping does nothing.

## Timeline view

The timeline panel shows:

- the transport position and timecode,
- audio track waveforms,
- `at()` events and `between()` ranges as markers and bars, labelled with the source file and line (click to jump to the code),
- markers and tempo map.

Play and pause the transport with its buttons, and click or drag on the ruler to go somewhere else. While the ruler has the focus, the left and right arrow keys move by a second. With external timecode, it only shows where that is. Hold ⌘ while scrolling to zoom. **Follow** keeps the position in view while it plays.

You can't change what is on the timeline there: the panel is **read-only** in v1. Editing on the timeline (dragging events, which would rewrite code) is planned after v1.

[examples/timecoded-show](../../examples/timecoded-show/) is a whole show that is made like this.
