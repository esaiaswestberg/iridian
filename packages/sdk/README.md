# @iridian-dmx/sdk

The API for writing shows for [Iridian](https://github.com/esaiaswestberg/iridian), a DMX lighting app for macOS in which your show is code.

In Iridian, fixtures, groups, faders and buttons, effects, cues and timecode tracks are all TypeScript. The app runs that code in real time and drives your lights over Art-Net, sACN or USB-DMX, and a 3D visualizer shows the result.

```ts
import { fixture, group, surface, sine } from '@iridian-dmx/sdk'
import { MovingWash } from '@iridian-dmx/fixtures-generic'

export const washes = group('washes', [1, 2, 3, 4].map(i =>
  fixture(MovingWash, {
    id: `wash${i}`,
    universe: 1,
    address: 1 + (i - 1) * 11,
    mode: '11ch',
    position: [-3.75 + i * 1.5, 6, 0],
  })
))

const main   = surface('Main', { grid: [12, 8] })
const master = main.fader('Master', { at: [0, 0], size: [1, 4] })
const speed  = main.fader('Speed',  { at: [1, 0], size: [1, 4], range: [60, 180], default: 120 })

washes.dimmer.set(() => master.value)
washes.color.set(sine({ bpm: speed, from: 'red', to: 'blue' }).fan(washes.leftToRight()))
```

## What this package is for

Shows run inside Iridian, which has its own copy of this package. In a show's project, the package gives your editor the types, so that it can complete and check your code. The code cannot drive lights without Iridian.

The easiest way to start is with a new project, which has it already:

```bash
npx @iridian-dmx/create my-show
```

Or add it to a project of your own:

```bash
npm install --save-dev @iridian-dmx/sdk @iridian-dmx/fixtures-generic
```

Then open the folder in Iridian with **File → Open Project…**. Iridian runs the code again whenever you save.

## What is in it

- **Fixtures and groups:** `fixture`, `group`, `select`, and `defineFixture` for your own fixture types.
- **Controls:** `surface`, with faders, buttons, encoders, colour pickers and XY pads.
- **Effects:** `effect`, `layer`, and generators such as `sine`, `square`, `ramp`, `noise` and `steps`.
- **Cues:** `cue` and `cueStack`.
- **Time:** `tempo`, `transport`, `track`, `at` and `between`.
- **Inputs:** `midi`, `osc` and `audio`.
- **Colour:** `color`, `rgb`, `hsv`, `kelvin` and `mix`.
- **Signals:** `signal`, `computed` and `onChange`.
- **The stage**, in `@iridian-dmx/sdk/stage`: floors, decks, boxes, trusses, screens and models for the 3D view.

The package also has `iridian.schema.json`, the JSON schema of a project's `iridian.json`.

## Documentation

- [Getting started](https://github.com/esaiaswestberg/iridian/blob/main/docs/guide/getting-started.md)
- [The guide](https://github.com/esaiaswestberg/iridian/tree/main/docs/guide): fixtures, groups, controls, effects, cues, the timeline, inputs, outputs and the stage
- [The API reference](https://esaiaswestberg.github.io/iridian/)

## Versions

Use the same version of this package as of Iridian, as fixture packages are checked against it. Projects made with `@iridian-dmx/create` do this already.

## Licence

MIT, so that your shows can have any licence. Iridian itself is GPL-3.0.
