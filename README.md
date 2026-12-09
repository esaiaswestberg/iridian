# Iridian

[![CI](https://github.com/esaiaswestberg/iridian/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/esaiaswestberg/iridian/actions/workflows/ci.yml)

**Lighting control you program.**

Iridian is a DMX lighting design and playback application in which your show is code. Fixtures, groups, faders, buttons, effects, cues and timecode tracks are all written in TypeScript. The app runs that code in real time and drives your lights over Art-Net, sACN or USB-DMX. A 3D visualizer shows the result.

```ts
import { fixture, group, surface, sine } from '@iridian-dmx/sdk'
import { MacAura } from '@iridian-dmx/fixtures-martin'

export const washes = group('washes', [1, 2, 3, 4].map(i =>
  fixture(MacAura, {
    id: `wash${i}`,
    universe: 1,
    address: 1 + (i - 1) * 14,
    mode: 'Extended',
    position: [-3.75 + i * 1.5, 6, 0],
    rotation: [0, 0, 180],
  })
))

const main   = surface('Main', { grid: [12, 8] })
const master = main.fader('Master', { at: [0, 0], size: [1, 4] })
const speed  = main.fader('Speed',  { at: [1, 0], size: [1, 4], range: [60, 180], default: 120 })

washes.dimmer.set(() => master.value)
washes.color.set(sine({ bpm: speed, from: 'red', to: 'blue' }).fan(washes.leftToRight()))
```

> **Status:** pre-alpha. So far, Iridian can control fixtures from TypeScript over Art-Net and sACN, with faders, buttons, MIDI and OSC: see [Getting started](docs/guide/getting-started.md). The documents in [`docs/`](docs/) describe what we are building, and the plan lives in [GitHub milestones and issues](https://github.com/esaiaswestberg/iridian/milestones).

## Highlights (planned for v1)

- **Code-first:** fixtures, groups, control surfaces, effects and cues are TypeScript in a plain project folder. You can use git, your own editor, or the built-in one.
- **Live reload while programming,** and a **Show Lock** mode for performances.
- **Real fixture libraries:** import from the Open Fixture Library, GDTF and QLC+, or install Iridian fixture packages.
- **Abstract attributes:** write `dimmer`, `color`, `pan` and `tilt`, and Iridian maps them to each fixture's channels.
- **Outputs:** Art-Net, sACN, Enttec USB Pro and Open DMX, and other USB-DMX interfaces, with RDM.
- **Inputs:** MIDI, OSC, Ableton Link, MIDI clock and audio analysis.
- **Time:** MTC, LTC, Art-Net Timecode, or Iridian's own clock with audio playback.
- **3D visualizer** with beams, stage geometry written in code, and venue model import.
- **macOS** first. Other platforms will follow after v1.

## Documentation

Start at [docs/README.md](docs/README.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[GPL-3.0](LICENSE), except for [`@iridian-dmx/sdk`](packages/sdk) and [fixture packages](packages/fixtures-generic), which are MIT so that your shows can use any licence.
