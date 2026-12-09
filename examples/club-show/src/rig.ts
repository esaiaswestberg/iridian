import { ledBar, MovingSpot, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import { fixture, group } from '@iridian-dmx/sdk'

export const pars = group(
  'pars',
  [-3, -1, 1, 3].map((x, i) =>
    fixture(RgbwPar, {
      id: `par${i + 1}`,
      universe: 1,
      address: 1 + i * 5,
      mode: '5ch',
      position: [x, 4, 3],
    }),
  ),
)

// Declared in the order of their cables. Effects use their positions instead.
export const washes = group(
  'washes',
  [-1, 1, -3, 3, -5, 5].map((x, i) =>
    fixture(MovingWash, {
      id: `wash${i + 1}`,
      universe: 1,
      address: 101 + i * 11,
      mode: '11ch',
      position: [x, 5, 0],
    }),
  ),
)

export const spots = group(
  'spots',
  [-2, 2].map((x, i) =>
    fixture(MovingSpot, {
      id: `spot${i + 1}`,
      universe: 1,
      address: 201 + i * 10,
      mode: '10ch',
      position: [x, 5, -1],
    }),
  ),
)

export const bars = group(
  'bars',
  [-1.5, 1.5].map((x, i) =>
    fixture(ledBar(8), {
      id: `bar${i + 1}`,
      universe: 2,
      address: 1 + i * 24,
      mode: 'rgb',
      position: [x, 1, -2],
    }),
  ),
)

export const all = group('all', [pars, washes, spots, bars])
