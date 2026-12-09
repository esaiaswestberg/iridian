import { cue, cueStack, effect, sine, surface, tempo } from '@iridian-dmx/sdk'
import { bars, front, hazer, sides, spots, washes } from './rig'

tempo.bpm = 120
hazer.fog.set(0.3)

const main = surface('Main', { grid: [6, 3] })

/** The washes swing. */
const swing = effect('Swing', {
  target: washes.leftToRight(),
  attributes: {
    pan: sine({ beats: 8, from: -35, to: 35 }).fan(1),
    tilt: sine({ beats: 16, from: -45, to: -5 }),
  },
  fadeIn: 2,
  fadeOut: 2,
})

/** Colours that run along the bars. */
const run = effect('Run', {
  target: bars.cells(),
  attributes: { color: sine({ beats: 4, from: 'blue', to: 'magenta' }).fan() },
  fadeIn: 1,
  fadeOut: 1,
})

const show = cueStack('Show', {
  cues: [
    cue('Before', { fade: 3 }, () => {
      washes.dimmer.set(0.5)
      washes.color.set('blue')
      washes.tilt.set(-25)
    }),
    cue('Verse', { fade: 2 }, () => {
      washes.dimmer.set(0.8)
      washes.color.set('cyan')
      front.dimmer.set(0.6)
      front.color.set('amber')
      spots.dimmer.set(0.8)
      spots.tilt.set(25)
      swing.start()
    }),
    cue('Chorus', { fade: 1 }, () => {
      washes.color.set('magenta')
      sides.dimmer.set(1)
      sides.color.set('red')
      spots.gobo.set('Stars')
      bars.dimmer.set(0.3)
      bars.color.set('blue')
      run.start()
    }),
    cue('After', { fade: 4, release: true }, () => {
      swing.stop()
      run.stop()
      front.dimmer.set(0.4)
    }),
  ],
  tracking: true,
})

main.cueStack(show, { at: [0, 0], size: [4, 3], key: 'Space' })
main.button('Swing', { at: [4, 0], mode: 'toggle' }).bind(swing)
main.button('Run', { at: [4, 1], mode: 'toggle' }).bind(run)

// So that there is something to see before the first cue.
washes.color.set('blue')
washes.dimmer.set(0.3)
