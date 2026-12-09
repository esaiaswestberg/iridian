import { Dimmer, Hazer, MovingSpot, RgbaPar, RgbwPar } from '@iridian-dmx/fixtures-generic'
import { fixture, group } from '@iridian-dmx/sdk'

// A small theatre. x is to the audience's right, y is up and z is towards the audience.

/** The lights over the audience, on two dimmer channels. */
export const house = group(
  'house',
  [-4, 4].map((x, i) =>
    fixture(Dimmer, {
      id: `house${i + 1}`,
      patch: `1.${1 + i}`,
      mode: '1ch',
      position: [x, 7, 10],
    }),
  ),
)

/** Front light: four conventional lanterns on a bar over the audience, one for each area. */
export const front = group(
  'front',
  [-4.5, -1.5, 1.5, 4.5].map((x, i) =>
    fixture(Dimmer, {
      id: `front${i + 1}`,
      name: `Front ${i + 1}`,
      patch: `1.${11 + i}`,
      mode: '1ch',
      position: [x, 7, 6],
    }),
  ),
)

/** Backlight: LED pars behind the actors. It outlines them and colours the air. */
export const back = group(
  'back',
  [-3, 0, 3].map((x, i) =>
    fixture(RgbwPar, {
      id: `back${i + 1}`,
      name: `Back ${i + 1}`,
      patch: `1.${21 + i * 5}`,
      mode: '5ch',
      position: [x, 6, -3],
    }),
  ),
)

/** Floods on the floor that light the cyc, the cloth at the back of the stage. */
export const cyc = group(
  'cyc',
  [-4.5, -1.5, 1.5, 4.5].map((x, i) =>
    fixture(RgbaPar, {
      id: `cyc${i + 1}`,
      name: `Cyc ${i + 1}`,
      patch: `1.${41 + i * 5}`,
      mode: '5ch',
      position: [x, 0, -5],
    }),
  ),
)

/** A special: one moving spot, for the soliloquy. */
export const spot = fixture(MovingSpot, {
  id: 'spot',
  name: 'Special',
  patch: '1.101',
  mode: '10ch',
  position: [0, 7, 2],
})

/** Haze makes the beams visible. */
export const hazer = fixture(Hazer, {
  id: 'hazer',
  patch: '1.121',
  mode: '2ch',
  position: [5, 0, -4],
})

/** Everything that lights the stage. */
export const stage = group('stage', [front, back, cyc, spot])
