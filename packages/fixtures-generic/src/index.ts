import { defineFixture } from '@iridian/sdk'

/** A conventional light on a dimmer channel. */
export const Dimmer = defineFixture({
  name: 'Dimmer',
  manufacturer: 'Generic',
  modes: {
    '1ch': [{ name: 'Dimmer', attribute: 'dimmer' }],
  },
})
