import {
  computed,
  fixture,
  surface,
  type Button,
  type Color,
  type Encoder,
  type Fader,
  type TriggerButton,
} from '../src'
import { Dimmer, RgbPar } from './rig'

const main = surface('Main', { grid: [12, 8], color: '#7a3cff' })
surface('Plain')
main.name satisfies string
main.label('Washes', { at: [0, 4] })
main.label('Spots', { at: [1, 4], size: [2, 1] })
// @ts-expect-error: not two numbers
surface('Other', { grid: [12] })
// @ts-expect-error: not a colour
surface('Other', { color: 'purple' })
// @ts-expect-error: it has to be somewhere
main.label('Lost', {})
// @ts-expect-error: it has to be somewhere
main.label('Lost')
// @ts-expect-error: three numbers
main.label('Deep', { at: [0, 0, 0] })
// @ts-expect-error: a text has no value
void main.label('Text', { at: [0, 0] }).value

const front = fixture(Dimmer, { id: 'front', patch: '1.1' })

const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
const speed = main.fader('Speed', { at: [1, 0], range: [60, 180], unit: 'BPM', step: 1 })
master satisfies Fader
master.value satisfies number
master.value = 0.5
master.range satisfies readonly [number, number]
master.label satisfies string
master.onChange((value, previous) => value - previous)
front.dimmer.set(master)
front.dimmer.set(() => master.value * speed.value)
computed(() => master.value / 2).value satisfies number
main.fader('A', { at: [0, 0], id: 'a', key: 'q', persist: false })
// @ts-expect-error: not a number
master.value = 'loud'
// @ts-expect-error: only the code says what it is
master.range = [0, 2]
// @ts-expect-error: not a number
main.fader('B', { at: [0, 0], default: 'full' })
// @ts-expect-error: a fader has an end
main.fader('B', { at: [0, 0], range: null })
// @ts-expect-error: a typo
main.fader('B', { at: [0, 0], defualt: 1 })
// @ts-expect-error: it has to be somewhere
main.fader('B', { default: 1 })
// @ts-expect-error: it cannot be pressed
master.onPress(() => {})

const zoom = main.encoder('Zoom', { at: [7, 0], range: [5, 50], step: 0.5 })
const endless = main.encoder('Endless', { at: [8, 0], range: null })
zoom satisfies Encoder
zoom.value satisfies number
endless.value += 1
endless.range satisfies readonly [number, number] | null
// @ts-expect-error: not a number
zoom.value = true
// @ts-expect-error: three numbers
main.encoder('C', { at: [0, 0], range: [0, 1, 2] })

const strobe = main.button('Strobe', { at: [2, 0], mode: 'flash' })
const blind = main.button('Blinder', { at: [3, 0], mode: 'toggle', default: true })
const next = main.button('GO', { at: [4, 0], mode: 'trigger' })
main.button('Plain', { at: [5, 0] }) satisfies Button
strobe satisfies Button
next satisfies TriggerButton
strobe.value satisfies boolean
blind.value = true
front.dimmer.set(() => (strobe.value ? 1 : 0))
const stop: () => void = next.onPress(() => strobe.press())
stop()
next.onRelease(() => strobe.release())
// @ts-expect-error: nothing to set it to
void next.value
// @ts-expect-error: not true or false
blind.value = 1
// @ts-expect-error: a button is no dimmer
front.dimmer.set(strobe)
// @ts-expect-error: no such mode
main.button('Other', { at: [0, 0], mode: 'latch' })
// @ts-expect-error: never on
main.button('Other', { at: [0, 0], mode: 'trigger', default: true })

const pos = main.xy('Position', { at: [5, 0], size: [2, 2], x: [-180, 180], y: [-90, 90] })
pos.value.x satisfies number
pos.value = { x: 1, y: 2 }
front.dimmer.set(() => pos.value.x / 180)
// @ts-expect-error: the whole value has to be set
pos.value.x = 1
// @ts-expect-error: no y
pos.value = { x: 1 }
// @ts-expect-error: no y
main.xy('Other', { at: [0, 0], default: { x: 1 } })

const tint = main.colorPicker('Tint', { at: [8, 0], size: [2, 2], default: 'amber' })
tint.value satisfies Color
tint.value = 'red'
tint.value = '#ff8800'
tint.value = tint.value.with({ uv: 1 })
const par = fixture(RgbPar, { id: 'par', patch: '1.10' })
par.color.set(tint)
// @ts-expect-error: no such colour
tint.value = 'gravy'
// @ts-expect-error: no such colour
main.colorPicker('Other', { at: [0, 0], default: 'gravy' })
// @ts-expect-error: a colour is no dimmer
front.dimmer.set(tint)

const pick = main.select('Gobo', { at: [10, 0], options: ['open', 'dots', 'breakup'] })
pick.value satisfies 'open' | 'dots' | 'breakup'
pick.value = 'dots'
pick.options satisfies readonly ('open' | 'dots' | 'breakup')[]
main.select('Gobo', { at: [10, 0], options: ['open', 'dots'], default: 'dots' })
// @ts-expect-error: not an option
pick.value = 'stars'
// @ts-expect-error: not an option
if (pick.value === 'stars') throw new Error()
// @ts-expect-error: not an option
main.select('Gobo', { at: [10, 0], options: ['open', 'dots'], default: 'stars' })
// @ts-expect-error: nothing to choose from
main.select('Gobo', { at: [10, 0] })
