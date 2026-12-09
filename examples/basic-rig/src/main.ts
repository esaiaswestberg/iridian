import { group, hsv, select } from '@iridian-dmx/sdk'
import { bar, pars, spots, washes } from './rig'

// The same code works for all fixtures, however they make their colours.
export const all = group('all', [pars, washes, spots, bar])
all.dimmer.set(1)
all.color.set('red')

// Brighter from left to right.
pars.leftToRight().dimmer.set(({ index, count }) => (index + 1) / count)

// Whatever moves, including what is added later.
select({ has: ['pan', 'tilt'] }).tilt.set(45)
washes.mirrored().pan.set(({ time }) => Math.sin(time) * 30)
select({ tag: 'back', has: 'color' }).color.set('blue')
spots.gobo.set('Stars')

// A rainbow that moves along the bar.
bar.cells.forEach((cell, i) => {
  cell.color.set(({ time }) => hsv(i * 45 + time * 60, 1, 1))
})
