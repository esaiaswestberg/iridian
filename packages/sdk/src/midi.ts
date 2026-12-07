import { bridge, checkInteger } from './bridge'
import { Callback } from './callback'
import { Presses } from './control'
import { later, onInput } from './input'
import { type Signal, State } from './signal'

/** Something that a MIDI device sends, such as the place of a fader: from 0 to 1. */
export type MidiValue = Signal<number>

/** A key or a pad. The value is how hard it is pressed, from 0 to 1. It is 0 when it is let go of. */
export interface MidiNote extends MidiValue {
  /** Calls a function when it is pressed, with how hard. Returns a function that stops it. */
  onPress(callback: (velocity: number) => unknown): () => void
  /** Calls a function when it is let go of. Returns a function that stops it. */
  onRelease(callback: () => unknown): () => void
}

/** A message from a MIDI device. Unlike those of signals, numbers are as MIDI has them. */
export type MidiMessage = {
  /** The message itself, in bytes. */
  readonly data: readonly number[]
} & (
  | {
      readonly type: 'noteOn'
      readonly channel: number
      readonly note: number
      readonly velocity: number
    }
  | {
      readonly type: 'noteOff'
      readonly channel: number
      readonly note: number
      readonly velocity: number
    }
  | {
      readonly type: 'cc'
      readonly channel: number
      readonly controller: number
      readonly value: number
    }
  /** The value is from 0 to 16383, and 8192 in the middle. */
  | { readonly type: 'pitchBend'; readonly channel: number; readonly value: number }
  | { readonly type: 'programChange'; readonly channel: number; readonly program: number }
  /** How hard all keys are held down. */
  | { readonly type: 'aftertouch'; readonly channel: number; readonly value: number }
  /** How hard one key is held down. */
  | {
      readonly type: 'noteAftertouch'
      readonly channel: number
      readonly note: number
      readonly value: number
    }
  | { readonly type: 'sysex' }
  /** Such as start and stop. */
  | { readonly type: 'other' }
)

/** A MIDI device. */
export interface MidiDevice {
  readonly name: string
  /** Whether it is connected. */
  readonly connected: Signal<boolean>
  /**
   * A fader or a knob.
   *
   * @param channel From 1 to 16.
   * @param controller From 0 to 127.
   */
  cc(channel: number, controller: number): MidiValue
  /**
   * A key or a pad.
   *
   * @param channel From 1 to 16.
   * @param note From 0 to 127.
   */
  note(channel: number, note: number): MidiNote
  /**
   * The pitch wheel, or a fader that sends the same. In the middle, it is 0.5.
   *
   * @param channel From 1 to 16.
   */
  pitchBend(channel: number): MidiValue
  /** Calls a function with every message. Returns a function that stops it. */
  onMessage(callback: (message: MidiMessage) => unknown): () => void
}

/** By name. */
const devices = new Map<string, Device>()
/** By number. */
const numbers: Device[] = []

onInput('midi', ({ device, data, again }) => numbers[device]?.receive(data, again))
onInput('midiConnected', ({ device, connected }) => numbers[device]?.setConnected(connected))

/**
 * A MIDI device. Its name is one from `inputs.midi` in `iridian.json`, or that of the device itself.
 *
 * ```ts
 * const apc = midi('APC40')
 * front.dimmer.set(apc.cc(1, 48))
 * ```
 */
export function midi(name: string): MidiDevice {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`midi() needs the name of a device, not ${bridge().inspect(name)}`)
  }
  const known = devices.get(name)
  if (known) return known
  const { number, connected, messages } = bridge().declareMidi(name)
  const device = new Device(name, connected)
  devices.set(name, device)
  numbers[number] = device
  for (const message of messages) device.receive(message, true)
  return device
}

class Device implements MidiDevice {
  readonly name: string
  readonly connected: State<boolean>
  /** By controller and channel. */
  readonly #controllers = new Map<number, State<number>>()
  readonly #notes = new Map<number, Note>()
  readonly #bends = new Map<number, State<number>>()
  readonly #callbacks = new Set<Callback<[MidiMessage]>>()

  constructor(name: string, connected: boolean) {
    this.name = name
    this.connected = new State(connected)
  }

  cc(channel: number, controller: number): MidiValue {
    checkChannel(channel)
    checkInteger(controller, 'A controller', 0, 127)
    return this.#cc(channel, controller)
  }

  #cc(channel: number, controller: number): State<number> {
    return getOrAdd(this.#controllers, key(channel, controller), () => new State(0))
  }

  note(channel: number, note: number): MidiNote {
    checkChannel(channel)
    checkInteger(note, 'A note', 0, 127)
    return this.#note(channel, note)
  }

  #note(channel: number, note: number): Note {
    return getOrAdd(this.#notes, key(channel, note), () => new Note())
  }

  pitchBend(channel: number): MidiValue {
    checkChannel(channel)
    return this.#bend(channel)
  }

  #bend(channel: number): State<number> {
    return getOrAdd(this.#bends, channel, () => new State(0.5))
  }

  onMessage(callback: (message: MidiMessage) => unknown): () => void {
    const added = new Callback(callback, 'an onMessage handler')
    this.#callbacks.add(added)
    return () => {
      if (this.#callbacks.delete(added)) added.forget()
    }
  }

  /** @param again Whether this is only about the state that the device is in. */
  receive(data: readonly number[], again: boolean): void {
    const message = parse(data)
    switch (message.type) {
      case 'cc':
        this.#cc(message.channel, message.controller).put(message.value / 127)
        break
      case 'pitchBend':
        this.#bend(message.channel).put(fromBend(message.value))
        break
      case 'noteOn':
        this.#note(message.channel, message.note).receive(message.velocity / 127, again)
        break
      case 'noteOff':
        this.#note(message.channel, message.note).receive(0, again)
        break
    }
    if (again) return
    for (const callback of this.#callbacks) later(() => callback.run(() => [message]))
  }

  setConnected(connected: boolean): void {
    this.connected.put(connected)
    // Nobody will let go of what is held.
    if (!connected) for (const note of this.#notes.values()) note.receive(0, false)
  }
}

class Note extends State<number> implements MidiNote {
  readonly #presses = new Presses<[number]>()

  constructor() {
    super(0)
  }

  receive(velocity: number, again: boolean): void {
    const held = this.latest() > 0
    this.put(velocity)
    if (again) return
    if (velocity > 0) this.#presses.press(velocity)
    else if (held) this.#presses.release()
  }

  onPress(callback: (velocity: number) => unknown): () => void {
    return this.#presses.onPress(callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.onRelease(callback)
  }
}

function checkChannel(channel: number): void {
  checkInteger(channel, 'A MIDI channel', 1, 16)
}

function key(channel: number, number: number): number {
  return channel * 128 + number
}

function getOrAdd<T>(map: Map<number, T>, key: number, make: () => T): T {
  const known = map.get(key)
  if (known !== undefined) return known
  const made = make()
  map.set(key, made)
  return made
}

/** From 0 to 1, with 0.5 exactly in the middle. */
function fromBend(value: number): number {
  return value <= 8192 ? value / 16384 : 0.5 + (value - 8192) / 8191 / 2
}

function parse(data: readonly number[]): MidiMessage {
  const [status = 0, a = 0, b = 0] = data
  const channel = (status & 0xf) + 1
  switch (status >> 4) {
    case 0x8:
      return { type: 'noteOff', channel, note: a, velocity: b, data }
    case 0x9:
      return { type: b > 0 ? 'noteOn' : 'noteOff', channel, note: a, velocity: b, data }
    case 0xa:
      return { type: 'noteAftertouch', channel, note: a, value: b, data }
    case 0xb:
      return { type: 'cc', channel, controller: a, value: b, data }
    case 0xc:
      return { type: 'programChange', channel, program: a, data }
    case 0xd:
      return { type: 'aftertouch', channel, value: a, data }
    case 0xe:
      return { type: 'pitchBend', channel, value: a + b * 128, data }
    default:
      return { type: status === 0xf0 ? 'sysex' : 'other', data }
  }
}
