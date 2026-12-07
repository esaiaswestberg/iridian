import { cue, cueStack, group, signal, sine, surface, type CueStack } from '../src'
import { head, par } from './rig'

const pars = group('cue pars', [par])
const level = signal(1)
const song = cueStack('Song', {
  layer: 'cues',
  tracking: true,
  cues: [
    cue('Intro', { fade: 2 }, () => {
      pars.dimmer.set(0.4)
      head.pan.set(sine({ from: -30, to: 30 }))
    }),
    cue('Verse', () => {
      pars.dimmer.set(() => level.value)
      level.value = 0.5
    }),
    cue('Out', { delay: 1, fades: { color: 1 }, follow: 'beat', fade: 4, release: true }),
  ],
})
const any: CueStack = cueStack('Other', { cues: [cue('A')] })
any.go()
song.go()
song.back()
song.goTo('Verse')
song.release()
song.release(2)
const current: 'Intro' | 'Verse' | 'Out' | null = song.current
console.log(current)

surface('cues').cueStack(song, { at: [0, 0], size: [4, 2], key: 'Space' })

// @ts-expect-error: no such cue
song.goTo('Chorus')
// @ts-expect-error: use goTo()
song.current = 'Verse'
cue('x', { follow: 2 })
// @ts-expect-error: not a cue stack
surface('x').cueStack('Song', { at: [0, 0] })
// @ts-expect-error: not a beat
cue('x', { follow: 'bar' })
// @ts-expect-error: no such attribute
cue('x', { fades: { colour: 2 } })
// @ts-expect-error: not a cue
cueStack('x', { cues: ['Intro'] })
// @ts-expect-error: not a number
cue('x', { fade: '2' })
