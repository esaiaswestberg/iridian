import { defineFixture, fixture } from '../src'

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

export const Head = defineFixture({
  name: 'Head',
  manufacturer: 'Test',
  shape: 'moving-head',
  modes: {
    full: [
      { name: 'Dimmer', attribute: 'dimmer' },
      { name: 'Pan', attribute: 'pan' },
      {
        name: 'Gobo',
        attribute: 'gobo',
        ranges: [
          { range: [0, 9], value: 'Open' },
          { range: [10, 19], value: 'Dots' },
        ],
      },
    ],
  },
})

export const par = fixture(RgbPar, { id: 'par', patch: '1.1' })
export const head = fixture(Head, { id: 'head', patch: '1.4' })
