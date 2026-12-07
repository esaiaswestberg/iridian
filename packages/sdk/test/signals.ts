import { computed, fixture, group, onChange, signal, universe, type Signal } from '../src'
import { Dimmer } from './rig'

const level = signal(0.5)
const mode = signal<'calm' | 'wild'>('calm')
const half = computed(() => level.value * 0.5)

level.value satisfies number
level.value += 0.1
mode.value = 'wild'
half.value satisfies number
half satisfies Signal<number>
level satisfies Signal<number>
// @ts-expect-error: not a number
level.value = 'loud'
// @ts-expect-error: no such mode
mode.value = 'mild'
// @ts-expect-error: it follows from others
half.value = 1
// @ts-expect-error: it needs a function
computed(level.value)

level.onChange((value, previous) => console.log(value - previous))
onChange(level, (value) => value.toFixed())
onChange(
  () => `${mode.value}!`,
  (value, previous) => value.length - previous.length,
)
const stop = onChange(mode, (value) => value satisfies 'calm' | 'wild')
stop()
// @ts-expect-error: it is a number
level.onChange((value) => value.length)
// @ts-expect-error: not a signal
onChange(5, () => {})

// Signals set attributes, if they have the right type.
const front = fixture(Dimmer, { id: 'front', patch: '1.1' })
front.dimmer.set(level)
front.dimmer.set(half)
front.dimmer.set(() => level.value)
group('all', [front]).dimmer.set(half)
universe(1).channel(5).set(level)
// @ts-expect-error: not a number
front.dimmer.set(mode)
// @ts-expect-error: not a number
front.dimmer.set(() => mode.value)
// @ts-expect-error: not a number
group('more', [front]).dimmer.set(mode)
