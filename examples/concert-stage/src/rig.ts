import { Hazer, ledBar, MovingSpot, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import { fixture, group } from '@iridian-dmx/sdk'
import { backTruss, frontTruss, towers } from './stage'

/** They light the band from the front. */
export const front = group(
  'front',
  [0.15, 0.3, 0.45, 0.55, 0.7, 0.85].map((along, i) =>
    fixture(RgbwPar, {
      id: `front${i + 1}`,
      universe: 1,
      address: 1 + i * 5,
      mode: '5ch',
      on: frontTruss.at(along),
      // Upstage.
      rotation: [40, 0, 0],
    }),
  ),
)

export const washes = group(
  'washes',
  [0.05, 0.18, 0.31, 0.44, 0.56, 0.69, 0.82, 0.95].map((along, i) =>
    fixture(MovingWash, {
      id: `wash${i + 1}`,
      universe: 1,
      address: 101 + i * 11,
      mode: '11ch',
      on: backTruss.at(along),
    }),
  ),
)

/** They stand on the floor, upside down. */
export const spots = group(
  'spots',
  [-4.5, -2.8, 2.8, 4.5].map((x, i) =>
    fixture(MovingSpot, {
      id: `spot${i + 1}`,
      universe: 1,
      address: 201 + i * 10,
      mode: '10ch',
      position: [x, 0.35, -6.5],
      rotation: [0, 0, 180],
    }),
  ),
)

/** In front of the towers, from the side. */
export const sides = group(
  'sides',
  towers.flatMap((tower, t) =>
    [0.4, 0.9].map((up, i) =>
      fixture(RgbwPar, {
        id: `side${t * 2 + i + 1}`,
        universe: 1,
        address: 301 + (t * 2 + i) * 5,
        mode: '5ch',
        on: tower.at(up),
        // Across the stage.
        rotation: [0, 0, t === 0 ? 60 : -60],
      }),
    ),
  ),
)

/** Along the front of the drum riser. They shine at the audience. */
export const bars = group(
  'bars',
  [-1.3, 0, 1.3].map((x, i) =>
    fixture(ledBar(8), {
      id: `bar${i + 1}`,
      universe: 2,
      address: 1 + i * 24,
      mode: 'rgb',
      position: [x, 0.35, -3.65],
      rotation: [-90, 0, 0],
    }),
  ),
)

export const hazer = fixture(Hazer, {
  id: 'hazer',
  patch: '1.401',
  mode: '1ch',
  position: [-5, 0.15, -7],
})
