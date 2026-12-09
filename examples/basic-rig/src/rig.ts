import { ledBar, MovingSpot, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import { fixture, group } from '@iridian-dmx/sdk'

// Four pars along the front, declared in the order of their cables rather than from left to right.
export const pars = group(
  'pars',
  [-1, 1, -3, 3].map((x, i) =>
    fixture(RgbwPar, {
      id: `par${i + 1}`,
      universe: 1,
      address: 1 + i * 5,
      mode: '5ch',
      position: [x, 4, 3],
      tags: ['front'],
    }),
  ),
)

export const washes = group(
  'washes',
  [-2, 2].map((x, i) =>
    fixture(MovingWash, {
      id: `wash${i + 1}`,
      universe: 1,
      address: 101 + i * 11,
      mode: '11ch',
      position: [x, 5, 0],
      tags: ['back'],
    }),
  ),
)

// These make colours with a wheel.
export const spots = group(
  'spots',
  [-4, 4].map((x, i) =>
    fixture(MovingSpot, {
      id: `spot${i + 1}`,
      universe: 1,
      address: 201 + i * 10,
      mode: '10ch',
      position: [x, 5, 0],
      tags: ['back'],
    }),
  ),
)

export const bar = fixture(ledBar(8), {
  id: 'bar',
  name: 'LED bar',
  patch: '2.1',
  mode: 'rgb',
  position: [0, 1, -2],
  tags: ['floor'],
})
