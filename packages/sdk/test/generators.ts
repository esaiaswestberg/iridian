import { signal, sine, type Generator } from '../src'
import { par, head } from './rig'

head.dimmer.set(sine())
head.dimmer.set(sine({ beats: 4, from: 0.2, to: 1 }))
head.dimmer.set(sine({ bpm: signal(90), from: signal(0.5) }), { layer: 'fx' })
head.pan.set(sine({ hz: () => 0.5, from: -90, to: 90 }))
par.color.set(sine())
par.color.set(sine({ from: 'red', to: 'blue' }))
const fade = sine({ from: 'red', to: '#00f' })
par.color.set(fade)
const level: Generator<number> = sine({ to: 0.5 })
head.dimmer.set(level)
// @ts-expect-error: not a level
head.dimmer.set(fade)
// @ts-expect-error: not a colour
par.color.set(level)
// @ts-expect-error: no such colour
par.color.set(sine({ from: 'beige' }))
// @ts-expect-error: not a number
sine({ beats: 'four' })
// @ts-expect-error: no such option
sine({ beat: 4 })
// @ts-expect-error: not a value
signal(0).value = sine()
