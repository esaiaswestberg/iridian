import { at, between, tempo, track, transport } from '@iridian-dmx/sdk'
import { song, sway } from './looks'
import { pars, washes } from './rig'

track('assets/song.flac')

transport.tempoMap([{ at: 0, bpm: 120 }])
tempo.source = 'timeline'

transport.marker('verse', { bar: 9 })
transport.marker('chorus', { bar: 17 })
transport.marker('outro', { bar: 25 })
const { verse, chorus, outro } = transport.markers

at(0, () => song.goTo('Intro'))
at(verse, () => song.goTo('Verse'))
at(chorus, () => song.goTo('Chorus'))
at(outro, () => song.goTo('Outro'))
at('00:01:04:00', () => {
  song.release(3)
  transport.pause()
})

at({ bar: 13 }, () => sway.start())
at({ bar: 27 }, () => sway.stop())

// A bar of blue before the chorus, which makes it look even brighter.
between({ bar: 16 }, chorus, () => {
  pars.color.set('blue')
  pars.dimmer.set(1)
})

// The washes flash at the end of the chorus.
between({ bar: 24, beat: 3 }, outro, () => {
  washes.strobe.set(10)
})
