import { defineFixture } from '../src'

/** For other tests. */
export const Dimmer = defineFixture({
  name: 'Dimmer',
  manufacturer: 'Test',
  shape: 'par',
  modes: { dimmer: [{ name: 'Dimmer', attribute: 'dimmer' }] },
})

export const RgbPar = defineFixture({
  name: 'RGB',
  manufacturer: 'Test',
  shape: 'par',
  modes: {
    rgb: [
      { name: 'Red', attribute: 'color.red' },
      { name: 'Green', attribute: 'color.green' },
      { name: 'Blue', attribute: 'color.blue' },
    ],
  },
})
