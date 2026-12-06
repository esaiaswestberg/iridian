# Inputs

All inputs are exposed as **signals** and **events**, and can be **bound** to controls.

## Device aliases

Hardware names differ between machines, so `iridian.json` maps stable aliases to devices:

```json
"inputs": {
  "midi": { "APC40": "Akai APC40 mkII", "Pads": { "match": "Launchpad.*" } },
  "osc":  { "port": 9000 },
  "audio": { "device": "BlackHole 2ch", "channel": 1 }
}
```

## MIDI

```ts
import { midi } from '@iridian/sdk'

const apc = midi('APC40')

apc.cc(1, 48)                   // signal 0..1
apc.note(1, 53)                 // signal: velocity 0..1, 0 when released
apc.note(1, 53).onPress(v => ...)
apc.pitchBend(1)
apc.cc(1, 48).bind(master)      // two-way when feedback is enabled
apc.note(1, 53).bind(strobe, { feedback: { on: 5, off: 0 } })   // LED colours via velocity
apc.send.note(1, 53, 127)       // raw output
apc.onMessage(msg => ...)       // anything
```

Iridian supports hot-plugging. A device that is disconnected and reconnected resumes its bindings.

**MIDI clock** in is a tempo source (`tempo.source = 'midi-clock'`, with `tempo.midiClockDevice = 'APC40'`). **MTC** is a transport source (see [Timeline](timeline.md)).

## OSC

```ts
import { osc } from '@iridian/sdk'

osc('/main/master')                    // signal from the first float argument
osc('/main/master').bind(master)
osc.on('/cue/*/go', (msg) => ...)      // wildcard
osc.send('192.168.1.20:53000', '/go', [])   // e.g. to QLab
```

Bound controls send their value back to the last sender of that address (configurable), so TouchOSC layouts stay in sync.

## Ableton Link

```ts
tempo.source = 'link'
tempo.link.peers   // signal: number of peers
tempo.link.quantum = 4
```

## Audio analysis

```ts
import { audio } from '@iridian/sdk'

audio.level          // signal 0..1, RMS
audio.bands.low      // also .mid, .high
audio.bands.get(8)   // 8 log-spaced bands
audio.onset          // event: transient detected
audio.bpm            // estimated BPM signal
tempo.source = 'audio'
```

Analysis runs on the input set in `inputs.audio`, or on Iridian's own audio playback when a track is playing.
