import { defineFixture } from '../src'

/** For other tests. */
export const Dimmer = defineFixture({
  name: 'Dimmer',
  manufacturer: 'Test',
  shape: 'par',
  modes: { dimmer: [{ name: 'Dimmer', attribute: 'dimmer' }] },
})
