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

## Songs

`song()` puts audio on the timeline as `track()` does, and knows the song's bars and sections, how loud it is and when there are hits, from its **analysis**: a file next to the audio, such as `assets/song1.analysis.json` for `assets/song1.wav`.

```ts
import { bar, section, song } from '@iridian-dmx/sdk'

const opener = song('assets/song1.wav')
opener.at(section('chorus', 2), () => song1.goTo('Intro'))
opener.at(bar(33, 3), () => wave.start())
opener.during(section('bridge'), () => strobes.strobe.set(10))
opener.between(bar(48), opener.sectionEnd('outro'), () => strobes.dimmer.set(0.2))
```

In a song's `at()` and `between()`, `bar(17)` is bar 17 of the song, wherever the song is on the timeline, and a number is seconds from its start. `section('chorus', 2)` is the second chorus: a section is found by its name, or else by its kind. `opener.bar(17)`, `opener.section('chorus')` and `opener.time(12)` are points in that song for anywhere a time goes, such as `transport.seek()`.

Bars and sections are looked up in the analysis every time the code loads, and Iridian loads it again when the analysis changes, so moving a section in the analysis moves what is at it. A bar or a section that is not there is an error, where it is used.

How loud parts of the song are, and its hits, can drive values:

```ts
const kicks = opener.hits('kick')
strobes.dimmer.set(() => 0.3 + 0.7 * kicks.flash(0.2))
strobes.tilt.set(() => 20 + 40 * opener.level('vocals', 0.3))
```

- `level(name, smooth)` is from 0 to 1 where the transport is, the average over the last `smooth` seconds. Light that follows a level exactly flickers.
- `hits(name)` has the `times` of the hits, `since()` the last, `count()` up to now, and `flash(decay)`, which is 1 at a hit and falls to 0 over `decay` seconds.
- `opener.sections`, `opener.duration`, `opener.levels` and `opener.hitNames` say what the analysis has.

Without an analysis, a song plays as a track, has no bars or sections, and is never loud. There is a warning when the code loads.

### Analysing a song

**Analyse** in the timeline panel's toolbar listens to a song and writes its analysis. If the song has one already, the button says **Analyse again**, and Iridian asks first: what you corrected in the file would be lost. AI assistants can analyse songs too, with the tool `analyze_audio`.

Iridian's own analyser takes a moment and needs nothing else. It finds:

- the tempo and the bars, with changes of tempo and edits. Bar 1 is the first bar that starts with the audio or after it, counted back from the first beat that is heard.
- sections where the music changes, and a guess of each one's kind, with how sure it is. A part that comes back and is the loudest is taken for the chorus.
- the levels `mix`, `low` (up to 250 Hz), `mid` and `high` (from 4 kHz).
- the hits `kick`, `snare`, `hat`, `accent` (a strong onset), `riser` (the start of a build of the highs into a section) and `silence` (the start of a gap).

It is right about the beat in most songs with drums, and less often about sections and their kinds, which are for you or an AI assistant to correct. It counts 4 beats to a bar, and takes a tempo of 160 BPM or more for half of it, unless kicks are on every beat. Kicks, snares and hats are found in the whole mix, so a bass note can pass for a kick.

The analysis says which audio it was made from. When the audio changes, the timeline says **Changed**, and there is a warning when the code loads, as the bars may no longer be where the music has them.

### Analysing with a program of your own

A project can name a program to analyse songs with instead, in `iridian.json`:

```json
{ "analysis": { "provider": "python3 tools/analyse.py {file}" } }
```

It is a command for the shell, or a list of the program and its arguments, such as `["python3", "tools/analyse.py", "{file}"]`. `{file}` is the path of the audio, and it runs in the project's folder. Iridian asks before it runs for the first time, as it can do anything that you can.

- It prints the analysis on stdout, as JSON in the format below.
- It may print how far it is on stderr, a line of JSON each: `{"stage": "Separating stems", "progress": 0.4}`, with `progress` from 0 to 1. Other lines on stderr are shown if it fails.
- It fails with a code other than 0.

Iridian checks what it prints, adds `audio`, and writes the file. Keys of the program's own, which start with `x-`, are kept.

### The analysis file

```json
{
  "$schema": "https://raw.githubusercontent.com/esaiaswestberg/iridian/main/packages/sdk/analysis.schema.json",
  "version": 1,
  "duration": 238.4,
  "tempo": [
    { "at": 0.52, "bpm": 128, "bar": 1 },
    { "at": 120.43, "bpm": 128, "bar": 65 }
  ],
  "sections": [
    { "at": 0, "kind": "intro" },
    { "bar": 9, "kind": "verse" },
    { "bar": 25, "kind": "chorus", "confidence": 0.8 },
    { "bar": 41, "kind": "verse", "name": "Rap" }
  ],
  "levels": { "rate": 10, "curves": { "mix": "0012345...", "vocals": [0, 0.1, 0.4] } },
  "hits": { "kick": [0.52, 0.99, 1.46] }
}
```

Times are in seconds from the start of the audio.

- `tempo` has the parts of the song with a steady tempo, each with the number of its first bar and its `beatsPerBar` (4 if not given). Where an edit cuts a bar short, the next part starts with the next bar.
- A section starts `at` a time or at a `bar`, and lasts until the next one. Its `kind` is one of `intro`, `verse`, `pre-chorus`, `chorus`, `bridge`, `build`, `drop`, `breakdown` and `outro`. It can have a `name` as well, or instead. `confidence` is how sure what made it is of the kind.
- `levels` are from 0 to 1, `rate` a second: either numbers, or a string of one character each, from `0` for 0 to `_` for 1 (`0`–`9`, `A`–`Z`, `a`–`z`, `-`, `_`).
- `hits` are the times of hits, by what they are hits of.
- `audio` is the size and SHA-256 of the audio it was made from, which Iridian adds, to tell when the audio changes.
- Keys of your own start with `x-`.

You can write it by hand, or correct what made it: the timeline shows the bars and sections. [packages/sdk/analysis.schema.json](../../packages/sdk/analysis.schema.json) describes it for editors.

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
- audio track waveforms, and for songs their sections, bars and how loud they are, with **Analyse** for each,
- `at()` events and `between()` ranges as markers and bars, labelled with the source file and line (click to jump to the code),
- markers and tempo map.

Play and pause the transport with its buttons, and click or drag on the ruler to go somewhere else. While the ruler has the focus, the left and right arrow keys move by a second. With external timecode, it only shows where that is. Hold ⌘ while scrolling to zoom. **Follow** keeps the position in view while it plays.

You can't change what is on the timeline there: the panel is **read-only** in v1. Editing on the timeline (dragging events, which would rewrite code) is planned after v1.

[examples/timecoded-show](../../examples/timecoded-show/) is a whole show that is made like this.
