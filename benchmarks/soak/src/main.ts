// A show that runs for hours while scripts/soak.js reloads its code and moves its controls over OSC,
// to find leaks and late frames. 16 universes of sACN to 127.0.0.1.

import { ledBar, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import {
  cue,
  cueStack,
  effect,
  fixture,
  group,
  hsv,
  osc,
  sine,
  square,
  surface,
  triangle,
} from '@iridian-dmx/sdk'
import { hue } from './reloaded'

const washes = group(
  'washes',
  Array.from({ length: 160 }, (_, n) =>
    fixture(MovingWash, {
      id: `wash${n}`,
      universe: 1 + Math.floor(n / 40),
      address: 1 + (n % 40) * 11,
      mode: '11ch',
      position: [(n % 20) - 10, 8, Math.floor(n / 20)],
    }),
  ),
)

const pars = group(
  'pars',
  Array.from({ length: 400 }, (_, n) =>
    fixture(RgbwPar, {
      id: `par${n}`,
      universe: 5 + Math.floor(n / 100),
      address: 1 + (n % 100) * 5,
      mode: '5ch',
      position: [(n % 40) - 20, 6, Math.floor(n / 40)],
    }),
  ),
)

const bars = group(
  'bars',
  Array.from({ length: 168 }, (_, n) =>
    fixture(ledBar(8), {
      id: `bar${n}`,
      universe: 9 + Math.floor(n / 21),
      address: 1 + (n % 21) * 24,
      mode: 'rgb',
      position: [(n % 21) - 10, 2, Math.floor(n / 21)],
    }),
  ),
)

const main = surface('Main', { grid: [4, 2] })
const master = main.fader('Master', { at: [0, 0], size: [1, 2], default: 1 })
const speed = main.fader('Speed', { at: [1, 0], size: [1, 2], range: [0.25, 4], default: 1 })
const flash = main.button('Flash', { at: [2, 0] })
const go = main.button('Go', { at: [2, 1], mode: 'trigger' })
const strobing = main.button('Strobe', { at: [3, 0], mode: 'toggle' })

osc('/soak/master').bind(master)
osc('/soak/speed').bind(speed, { range: [0.25, 4] })
osc('/soak/flash').bind(flash)
osc('/soak/go').bind(go)
osc('/soak/strobe').bind(strobing)

pars.dimmer.set(() => (flash.value ? 1 : 0.6 * master.value))
pars.color.set(hsv(hue))

const wave = effect('Wave', {
  target: washes.leftToRight(),
  attributes: {
    dimmer: sine({ beats: 2, from: 0.1, to: 1 }).fan(),
    pan: sine({ beats: 8, from: -40, to: 40 }).fan(0.5),
  },
  speed,
})
const shimmer = effect('Shimmer', {
  target: bars.cells(),
  attributes: {
    color: sine({ beats: 4, from: 'blue', to: 'magenta' }).fan(),
    dimmer: triangle({ beats: 1 }).fan(),
  },
  speed,
})
const strobe = effect('Strobe', {
  target: pars,
  attributes: { dimmer: square({ beats: 0.25 }) },
})
wave.start()
shimmer.start()
strobing.onChange((on) => (on ? strobe.start() : strobe.stop()))

const stack = cueStack('Looks', {
  cues: [
    cue('Blue', { fade: 2 }, () => washes.color.set('blue')),
    cue('Amber', { fade: 2 }, () => washes.color.set('amber')),
    cue('Magenta', { fade: 0.5 }, () => washes.color.set('magenta')),
  ],
})
// Starts over after the last cue.
go.onPress(() => (stack.current === 'Magenta' ? stack.goTo('Blue') : stack.go()))
stack.go()
