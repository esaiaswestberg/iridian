import {
  color,
  gen,
  group,
  kelvin,
  noise,
  ramp,
  random,
  saw,
  signal,
  sine,
  square,
  steps,
  triangle,
  type Generator,
} from '../src'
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

head.dimmer.set(square({ duty: signal(0.25) }))
head.dimmer.set(saw({ to: 0.5 }))
head.dimmer.set(ramp())
head.dimmer.set(triangle({ beats: 3 }))
head.pan.set(random({ from: -10, to: 10 }))
head.pan.set(noise({ hz: 0.5, from: -10, to: 10 }))
par.color.set(steps(['red', 'white', color('blue'), kelvin(3200)], { beats: 2 }))
const colors = steps(['red', 'white'])
par.color.set(colors)
head.dimmer.set(steps([0, signal(0.5), 1]))
head.gobo.set(steps(['Open', 'Dots']))
head.gobo.set(steps(['Open', 1]))
head.dimmer.set(gen(({ time, beat, index, count }) => (time + beat + index / count) % 1))
par.color.set(gen(() => 'red'))
// @ts-expect-error: no such gobo
head.gobo.set(steps(['Open', 'Stars']))
// @ts-expect-error: only square() has one
saw({ duty: 0.5 })
// @ts-expect-error: not a level
head.dimmer.set(gen(() => 'red'))
// @ts-expect-error: not a list
steps('red')

const pars = group('pars', [par])
pars.color.set(steps(['red', 'blue']).fan(pars.leftToRight(), 2).every(2).blocks(4))
head.dimmer.set(sine().fan().offset(0.25).scale(0.5, 1).reverse())
head.dimmer.set(
  sine({ beats: 2 })
    .fan(signal(0.5))
    .offset(() => 0.5),
)
head.dimmer.set(gen(() => 1).scale(signal(0), 1))
// @ts-expect-error: not an order
sine().fan('left')
// @ts-expect-error: only numbers can be scaled
steps(['red', 'blue']).scale(0, 1)
// @ts-expect-error: not a level
head.dimmer.set(steps(['red', 'blue']).fan())
