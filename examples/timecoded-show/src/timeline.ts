import { at, bar, section, song, tempo, transport } from '@iridian-dmx/sdk'
import { parts, sway } from './looks'
import { pars, washes } from './rig'

// The song, with its bars and sections from assets/song.analysis.json. Move a section there, and
// what happens at it moves too.
export const music = song('assets/song.flac')

// Effects keep time with the song.
transport.tempoMap([{ at: 0, bpm: 120 }])
tempo.source = 'timeline'

music.at(section('intro'), () => parts.goTo('Intro'))
music.at(section('verse'), () => parts.goTo('Verse'))
music.at(section('chorus'), () => parts.goTo('Chorus'))
music.at(section('outro'), () => parts.goTo('Outro'))
at('00:01:04:00', () => {
  parts.release(3)
  transport.pause()
})

music.at(bar(13), () => sway.start())
music.at(bar(27), () => sway.stop())

// A bar of blue before the chorus, which makes it look even brighter.
music.between(bar(16), section('chorus'), () => {
  pars.color.set('blue')
  pars.dimmer.set(1)
})

// The washes flash at the end of the chorus.
music.between(bar(24, 3), music.sectionEnd('chorus'), () => {
  washes.strobe.set(10)
})

// The washes breathe with the music in the outro.
music.during(section('outro'), () => {
  washes.dimmer.set(() => 0.2 + 0.3 * music.level('mix', 0.5))
})
