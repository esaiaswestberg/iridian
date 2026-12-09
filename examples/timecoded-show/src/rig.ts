import { MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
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

export const washes = group(
  'washes',
  [-4, -2, 2, 4].map((x, i) =>
    fixture(MovingWash, {
      id: `wash${i + 1}`,
      universe: 1,
      address: 101 + i * 11,
      mode: '11ch',
      position: [x, 5, 0],
    }),
  ),
)
