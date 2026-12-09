import { cue, cueStack } from '@iridian-dmx/sdk'
import { shimmer, sway, wave } from './effects'
import { bars, pars, spots, washes } from './rig'

/** One song. What a cue does not mention stays as it was, because the stack is tracking. */
export const song = cueStack('Song', {
  cues: [
    cue('Intro', { fade: 4 }, () => {
      washes.dimmer.set(0.4)
      washes.color.set('blue')
      washes.tilt.set(45)
    }),
    cue('Verse', { fade: 2, fades: { color: 0.5 } }, () => {
      washes.dimmer.set(0.8)
      washes.color.set('cyan')
      spots.dimmer.set(1)
      spots.tilt.set(30)
      sway.start()
    }),
    // Waits for a second, then fades. The drop comes on the beat after that.
    cue('Build', { fade: 4, delay: 1, follow: 'beat' }, () => {
      pars.dimmer.set(0.6)
      pars.color.set('amber')
      bars.dimmer.set(0.5)
      bars.color.set('blue')
    }),
    cue('Drop', { fade: 0 }, () => {
      pars.dimmer.set(1)
      washes.color.set('magenta')
      spots.gobo.set('Stars')
      wave.start()
      shimmer.start()
    }),
    cue('Out', { fade: 5, release: true }, () => {
      wave.stop()
      sway.stop()
      shimmer.stop()
    }),
  ],
  tracking: true,
})
