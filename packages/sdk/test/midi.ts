import { fixture, midi, onChange, type MidiMessage } from '../src'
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
