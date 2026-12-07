import { fixture, midi, onChange, surface, type MidiMessage } from '../src'
import { Dimmer } from './rig'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })
const apc = midi('APC40')

front.dimmer.set(apc.cc(1, 48))
front.dimmer.set(() => apc.note(1, 53).value * apc.pitchBend(1).value)
onChange(apc.connected, (connected: boolean) => console.log(connected))
const stop: () => void = apc.note(1, 53).onPress((velocity: number) => console.log(velocity))
stop()
apc.note(1, 53).onRelease(() => {})
apc.onMessage((message: MidiMessage) => {
  if (message.type === 'cc') console.log(message.controller, message.value)
  // @ts-expect-error: only some messages have this
  console.log(message.velocity)
  const first: number | undefined = message.data[0]
  console.log(first)
})

// @ts-expect-error: only the device can change these
apc.cc(1, 48).value = 1
// @ts-expect-error: whether it is connected is not up to the code
apc.connected.value = true
// @ts-expect-error: which controller?
apc.cc(1)
// @ts-expect-error: only notes are pressed
apc.cc(1, 48).onPress(() => {})
// @ts-expect-error: there is no time when it is let go of
apc.note(1, 53).onRelease((velocity: number) => console.log(velocity))
// @ts-expect-error: devices have names
midi(1)

const main = surface('Main')
const master = main.fader('Master', { at: [0, 0] })
const speed = main.encoder('Speed', { at: [1, 0], range: [60, 180] })
const strobe = main.button('Strobe', { at: [2, 0] })
const go = main.button('Go', { at: [3, 0], mode: 'trigger' })
const spot = main.xy('Spot', { at: [4, 0] })

const unbind: () => void = apc.cc(1, 48).bind(master, { feedback: true })
unbind()
apc.pitchBend(1).bind(speed)
const endless = main.encoder('Endless', { at: [5, 0], range: null })
apc.cc(1, 16).bind(endless, { relative: 'twos-complement' })
apc.cc(1, 17).bind(speed, { relative: 'sign-bit', feedback: true })
// @ts-expect-error: no such format
apc.cc(1, 16).bind(endless, { relative: 'yes' })
// @ts-expect-error: a button cannot be turned
apc.cc(1, 16).bind(strobe, { relative: 'offset-64' })
apc.cc(1, 49).bind(strobe, { feedback: true })
apc.note(1, 53).bind(strobe, { feedback: { on: 5, off: 0 } })
apc.note(1, 54).bind(go)
apc.send.note(1, 53, 127)
apc.send.message([0xf0, 1, 2, 0xf7])

// @ts-expect-error: it has two values
apc.cc(1, 48).bind(spot)
// @ts-expect-error: it has no value to send
apc.note(1, 54).bind(go, { feedback: true })
// @ts-expect-error: a fader is not on or off
apc.cc(1, 48).bind(master, { feedback: { on: 1, off: 0 } })
// @ts-expect-error: what about off?
apc.note(1, 53).bind(strobe, { feedback: { on: 5 } })
// @ts-expect-error: how hard?
apc.send.note(1, 53)
