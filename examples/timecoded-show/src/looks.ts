import { cue, cueStack, effect, sine } from '@iridian-dmx/sdk'
import { pars, washes } from './rig'

/** The parts of the song. The timeline goes from one to the next. */
export const parts = cueStack('Song', {
  cues: [
    cue('Intro', { fade: 4 }, () => {
      washes.dimmer.set(0.3)
      washes.color.set('blue')
      washes.tilt.set(45)
    }),
    cue('Verse', { fade: 1 }, () => {
      washes.dimmer.set(0.7)
      washes.color.set('cyan')
      washes.tilt.set(30)
      pars.dimmer.set(0.4)
      pars.color.set('amber')
    }),
    cue('Chorus', { fade: 0 }, () => {
      washes.dimmer.set(1)
      washes.color.set('magenta')
      washes.tilt.set(0)
      pars.dimmer.set(1)
      pars.color.set('white')
    }),
    cue('Outro', { fade: 4 }, () => {
      washes.dimmer.set(0.2)
      washes.color.set('blue')
      washes.tilt.set(60)
    }),
  ],
})

/** The washes swing from side to side, in time with the song. */
export const sway = effect('Sway', {
  target: washes.leftToRight(),
  attributes: { pan: sine({ beats: 8, from: -40, to: 40 }).fan(0.5) },
  fadeIn: 1,
  fadeOut: 2,
})
