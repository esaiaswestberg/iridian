// As much as anybody is likely to have: 256 universes that are full, where everything moves.

import { ledBar, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import {
  cue,
  cueStack,
  effect,
  fixture,
  group,
  layer,
  noise,
  output,
  sine,
  steps,
  surface,
  triangle,
} from '@iridian-dmx/sdk'

/** Calls a function for each place in some universes where a fixture with this many channels fits. */
function fill<T>(
  [first, last]: [number, number],
  channels: number,
  make: (universe: number, address: number, n: number) => T,
): T[] {
  const made: T[] = []
  for (let universe = first; universe <= last; universe++) {
    for (let address = 1; address + channels <= 513; address += channels) {
      made.push(make(universe, address, made.length))
    }
  }
  return made
}

const washes = group(
  'washes',
  fill([1, 128], 11, (universe, address, n) =>
    fixture(MovingWash, {
      id: `wash${n}`,
      universe,
      address,
      mode: '11ch',
      position: [(n % 77) - 38, 8, Math.floor(n / 77)],
    }),
  ),
)

const pars = group(
  'pars',
  fill([129, 192], 5, (universe, address, n) =>
    fixture(RgbwPar, { id: `par${n}`, universe, address, mode: '5ch' }),
  ),
)

const bars = group(
  'bars',
  fill([193, 256], 24, (universe, address, n) =>
    fixture(ledBar(8), { id: `bar${n}`, universe, address, mode: 'rgb' }),
  ),
)

const main = surface('Main', { grid: [4, 4] })
const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
const speed = main.fader('Speed', { at: [1, 0], size: [1, 4], range: [0.25, 4], default: 1 })

output.grandMaster = master

// What is below the effects.
washes.zoom.set(20)
washes.color.set('blue')
pars.dimmer.set(0.75)
// Computed by the script in every frame, for hundreds of them.
pars.where((par) => par.universe <= 132).dimmer.set(({ time }) => 0.5 + Math.sin(time) / 4)

const fx = layer('fx', { blend: 'ltp' })

effect('Move', {
  target: washes,
  layer: fx,
  attributes: {
    pan: sine({ beats: 8, from: -90, to: 90 }).fan(4),
    tilt: sine({ beats: 8, from: -40, to: 40 }).offset(0.25).fan(4),
    dimmer: sine({ beats: 2 }).fan(8),
    color: steps(['red', 'magenta', 'blue', 'cyan'], { beats: 1 }).fan(16),
  },
  speed,
}).start()

effect('Colour', {
  target: pars,
  layer: fx,
  attributes: { color: triangle({ beats: 4, from: 'orange', to: 'magenta' }).fan(8) },
}).start()

effect('Pixels', {
  target: bars.cells(),
  layer: fx,
  attributes: {
    color: sine({ beats: 4, from: 'blue', to: 'white' }).fan(32),
    dimmer: noise({ hz: 2 }),
  },
}).start()

const looks = cueStack('Looks', {
  layer: 'cues',
  cues: (['red', 'green', 'blue', 'white'] as const).map((color) =>
    cue(color, { fade: 2, follow: 1 }, () => {
      washes.color.set(color)
      pars.color.set(color)
    }),
  ),
})
looks.go()
