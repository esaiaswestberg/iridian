import { Dimmer } from '@iridian-dmx/fixtures-generic'
import { fixture } from '@iridian-dmx/sdk'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })

front.dimmer.set(0.5)
