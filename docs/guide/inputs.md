# Inputs

All inputs are exposed as **signals** and **events**, and can be **bound** to controls.

## Device aliases

Hardware names differ between machines, so `iridian.json` maps stable aliases to devices:

```json
"inputs": {
  "midi": { "APC40": "Akai APC40 mkII", "Pads": { "match": "Launchpad.*" } },
  "osc": { "port": 9000 }
}
```

A MIDI device is recognised by its exact name, or with `match` by a [regular expression](https://docs.rs/regex/latest/regex/#syntax) that is found in its name. `midi('Some device')` also works without an alias, if that is the name of the device. If a device is not there, the Log panel says which ones are.

## MIDI

<!--
```ts
import { surface } from '@iridian-dmx/sdk'

const main = surface('Main')
const master = main.fader('Master', { at: [0, 0] })
const speed = main.fader('Speed', { at: [1, 0], range: [60, 180] })
const strobe = main.button('Strobe', { at: [2, 0] })
```
-->

```ts
import { midi } from '@iridian-dmx/sdk'

const apc = midi('APC40')

apc.cc(1, 48)                   // signal 0..1
apc.note(1, 53)                 // signal: velocity 0..1, 0 when released
apc.note(1, 53).onPress((velocity) => console.log(velocity))
apc.pitchBend(1)                // signal 0..1
apc.cc(1, 48).bind(master)      // two-way when feedback is enabled
apc.note(1, 53).bind(strobe, { feedback: { on: 5, off: 0 } })   // LED colours via velocity
apc.send.note(1, 53, 127)       // raw output, also .cc, .pitchBend, .programChange and .message
apc.onMessage((message) => console.log(message))   // anything
```

To find out what a fader or a pad sends, log all messages and move it.

### Bindings

`bind` has a device move a fader or an encoder over all of its range, or press a button. A control can be bound to several inputs, and can still be moved on the surface. It returns a function that ends the binding.

Endless knobs can send **how far** they were turned, instead of where they are. There are three formats for that, and the knob's manual should say which it is:

```ts
const pan = main.encoder('Pan', { at: [3, 0], range: null })
apc.cc(1, 16).bind(pan, { relative: 'twos-complement' })   // or 'sign-bit' or 'offset-64'
```

Each step of the knob turns the control by its own `step`. The control doesn't need a range, unless the binding has `feedback`.

With `feedback`, the device also shows where the control is:

- For a fader or an encoder, that is for motors and rings of lights. While you move it by hand, its motor is left alone.
- For a button, that is for its light. `feedback: true` sends 127 while the button is on, and 0 while it is off. Many pads have colours instead, so give them as `{ on, off }`.

A device that is connected later is told everything then. Without `feedback`, and unless you use `send`, nothing is ever sent.

### Good to know

Channels are numbered from 1, and notes and controllers from 0. Signals are from 0 to 1, and a pitch wheel is 0.5 in the middle. Messages are as MIDI has them, so values there are from 0 to 127, and pitch bend from 0 to 16383 (8192 in the middle), but channels still count from 1. Clock ticks and timecode are left out.

Iridian supports hot-plugging. A device that is disconnected and reconnected resumes its bindings. Keys that are held when it is disconnected are let go of. Everything else stays where it was, also when the code changes: a light that is set to a knob does not move when you save. `apc.connected` is a signal, too.

### MIDI clock

`tempo.source = 'midi-clock'` has the [tempo](effects.md#tempo) follow the clock of a MIDI device. With several, it follows the first that sends one, until that is silent for a second. `tempo.midiClockDevice = 'APC40'` says which instead.

**Start** is the first beat of the first bar, and **continue** goes on from where **stop** or a song position left it. Until there is one of those, Iridian knows how fast the beats are but not where, so it counts its own. After **stop**, beats go on for as long as there is a clock. If it ends, they go on at the last tempo.

### MIDI timecode

`transport.source = 'mtc'` has the [transport](timeline.md#transport) follow MTC, with whatever frame rate it has. Like the clock, it can be from any device, unless `iridian.json` says which:

```json
"inputs": {
  "timecode": { "mtc": "APC40" }
}
```

## OSC

```ts
import { osc } from '@iridian-dmx/sdk'

osc('/main/master')                    // signal from the first number, or true/false
osc('/main/master').bind(master)
osc.on('/cue/*/go', (message) => console.log(message.args))   // wildcard
osc.send('192.168.1.20:53000', '/go', [])   // e.g. to QLab
```

`*` in a pattern stands for anything up to the next slash, `?` for one letter, `[ab]` for one of these letters, and `{one,two}` for one of those words.

Whole numbers are sent as such. For apps that insist on floats, there is `osc.float(1)`.

### Bindings

A bound control sends its value back to the last sender of that address, so TouchOSC layouts stay in sync. It can be told otherwise:

```ts
osc('/main/master').bind(master, { feedback: false })
osc('/main/master').bind(master, { feedback: '192.168.1.20:9001' })
osc('/main/speed').bind(speed, { range: [0, 100] }) // if the app does not send 0 to 1
```

### Ports

These can be set in `inputs.osc`:

| Key | Meaning |
|-----|---------|
| `port` | The port that Iridian listens on. Defaults to 9000 |
| `feedbackPort` | The port that others listen on for the values of bound controls. Defaults to the one that they send from. TouchOSC calls this its receive port |
| `host` | The address of the network to listen on, if not all. `127.0.0.1` is for apps on the same computer |

Iridian only listens if the code uses `osc()` or `osc.on()`.

## Ableton Link

[Link](https://www.ableton.com/link/) keeps the beat together with other apps on the same network, such as Live, Traktor or Serato.

```ts
import { tempo } from '@iridian-dmx/sdk'

tempo.source = 'link'
tempo.link.peers         // signal: how many other apps there are
tempo.link.quantum = 4   // how many beats there are in what all apps start at the same time
```

Beats and bars are then at the same time in all of them. The quantum is the length of a bar unless you set it, and can only be set while the code loads.

Iridian follows the tempo and never changes it, as long as there are other apps. When there are none, its own tempo counts, and can be set and tapped. As always with Link, apps that join later adopt the tempo that is already there.

## Audio analysis

```ts
import { audio } from '@iridian-dmx/sdk'

audio.level          // signal from 0 to 1: how loud it is (RMS)
audio.bands.low      // signal from 0 to 1, also .mid, .high
audio.bands.get(8)   // a list of 8 such signals, from the lowest frequencies to the highest
audio.onset.on(() => console.log('bang'))   // a drum, or anything else that starts to sound
audio.bpm            // signal: how fast the music is
tempo.source = 'audio'
```

The level is that of the sound wave, so 1 is as loud as it gets. Bands are in decibels, as the ear hears them: 0 is 60 dB quieter than 1. `low` is up to 250 Hz, and `high` is from 4 kHz.

`tempo.source = 'audio'` has the [tempo](effects.md#tempo) follow the music, beat by beat. It takes a few seconds to recognise it, between 70 and 180 BPM, and works best with drums. When there is nothing to follow, the tempo stays as it was.

If `transport.source` is `'audio'` and there are tracks, all this is about what Iridian plays. Otherwise, it is about an audio input, which `iridian.json` can choose:

```json
"inputs": {
  "audio": { "device": "Scarlett 2i2 USB", "channel": 1 }
}
```

By default, it is the first channel of the input that is chosen in the system settings. Iridian only listens if your code uses `audio` or `tempo.source = 'audio'`. macOS then asks whether it may use the microphone.
