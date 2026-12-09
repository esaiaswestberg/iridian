import { Dimmer } from '@iridian-dmx/fixtures-generic'
import { fixture } from '@iridian-dmx/sdk'

export const front = fixture(Dimmer, {
  id: 'front',
  universe: 1,
  address: 1,
})
