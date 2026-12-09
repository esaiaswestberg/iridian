import { effect, layer, sine, square } from '@iridian-dmx/sdk'
import { all, bars, washes } from './rig'
import { fxLevel, speed } from './surface'

// Effects replace the dimmers of cues, instead of only making them brighter.
const fx = layer('fx', { blend: 'ltp' })
fx.level = fxLevel

// Above everything but what is set by hand.
const strobes = layer('strobe', { priority: 50, blend: 'override' })

/** The washes get brighter and darker, from left to right. */
export const wave = effect('Wave', {
  target: washes.leftToRight(),
  attributes: { dimmer: sine({ beats: 2, from: 0.1, to: 1 }).fan() },
  fadeIn: 1,
  fadeOut: 2,
  speed,
})

/** The washes swing from side to side, each a little after the one to its left. */
export const sway = effect('Sway', {
  target: washes.leftToRight(),
  attributes: { pan: sine({ beats: 8, from: -40, to: 40 }).fan(0.5) },
  fadeIn: 2,
  fadeOut: 2,
  speed,
})

/** Colours that move along the bars. */
export const shimmer = effect('Shimmer', {
  target: bars.cells(),
  attributes: { color: sine({ beats: 4, from: 'blue', to: 'magenta' }).fan(), dimmer: 1 },
  fadeIn: 1,
  fadeOut: 1,
  speed,
})

/** Four flashes a beat. */
export const strobe = effect('Strobe', {
  target: all,
  layer: strobes,
  attributes: { dimmer: square({ beats: 0.25 }), color: 'white' },
})
