import { bridge, checkInteger } from './bridge'
import { Callback, frameTime } from './callback'
import {
  type Button,
  type Encoder,
  EventButton,
  type Fader,
  NumberControl,
  Presses,
  SwitchButton,
  type TriggerButton,
} from './control'
import { onFrameEnd } from './frame'
import { later, onInput } from './input'
import { type Signal, State } from './signal'

/** Something that a MIDI device sends, such as the place of a fader: from 0 to 1. */
export interface MidiValue extends Signal<number> {
  /**
   * Has it move a control, over all of the control's range. Returns a function that stops it.
   *
   * @param options With `feedback`, the device is told when the control is moved elsewhere, for
   *   faders that have a motor or knobs that have lights.
   */
  bind(control: Fader | Encoder, options?: { feedback?: boolean }): () => void
  /**
   * Has it press a button. Returns a function that stops it.
   *
   * @param options With `feedback`, the device is told whether the button is on, for its light.
   */
  bind(button: Button, options?: { feedback?: boolean | MidiFeedback }): () => void
  /** Has it press a button. Returns a function that stops it. */
  bind(button: TriggerButton): () => void
}

/** What is sent to the light of a button: the velocity of a note, or the value of a controller. */
export interface MidiFeedback {
  /** While the button is on, from 0 to 127. */
  readonly on: number
  /** While the button is off, from 0 to 127. */
  readonly off: number
}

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

/** Sends messages to a device. Numbers are as MIDI has them. */
export interface MidiSend {
  /** Presses a key, or sets the light of a pad. With a velocity of 0, it is let go of. */
  note(channel: number, note: number, velocity: number): void
  cc(channel: number, controller: number, value: number): void
  /** @param value From 0 to 16383. */
  pitchBend(channel: number, value: number): void
  programChange(channel: number, program: number): void
  /** Sends anything, such as a sysex message, in bytes. */
  message(data: readonly number[]): void
}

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
  /** Sends messages to it. */
  readonly send: MidiSend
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
  const device = new Device(name, number, connected)
  devices.set(name, device)
  numbers[number] = device
  for (const message of messages) device.receive(message, true)
  return device
}

class Device implements MidiDevice {
  readonly name: string
  readonly connected: State<boolean>
  readonly send: MidiSend
  readonly #number: number
  /** By what they are and where. */
  readonly #inputs = new Map<string, Value>()
  readonly #callbacks = new Set<Callback<[MidiMessage]>>()

  constructor(name: string, number: number, connected: boolean) {
    this.name = name
    this.#number = number
    this.connected = new State(connected)
    this.send = Object.freeze({
      note: (channel: number, note: number, velocity: number) => {
        checkNote(note)
        checkInteger(velocity, 'A velocity', 0, 127)
        this.#send(0x90, channel, note, velocity)
      },
      cc: (channel: number, controller: number, value: number) => {
        checkController(controller)
        checkInteger(value, 'A value', 0, 127)
        this.#send(0xb0, channel, controller, value)
      },
      pitchBend: (channel: number, value: number) => {
        checkInteger(value, 'A pitch bend', 0, 16383)
        this.#send(0xe0, channel, value & 127, value >> 7)
      },
      programChange: (channel: number, program: number) => {
        checkInteger(program, 'A program', 0, 127)
        this.#send(0xc0, channel, program)
      },
      message: (data: readonly number[]) => this.#sendData(data),
    })
  }

  #send(status: number, channel: number, ...data: number[]): void {
    checkChannel(channel)
    this.#sendData([status + channel - 1, ...data])
  }

  #sendData(data: readonly number[]): void {
    if (!Array.isArray(data) || data.length < 1 || data.length > LONGEST) {
      throw new TypeError(`A message has 1 to ${LONGEST} bytes, not ${bridge().inspect(data)}`)
    }
    for (const byte of data) checkInteger(byte, 'A byte', 0, 255)
    checkInteger(data[0], 'The first byte of a message', 128, 255)
    bridge().command({ type: 'midi', device: this.#number, data })
  }

  cc(channel: number, controller: number): MidiValue {
    checkChannel(channel)
    checkController(controller)
    return this.#cc(channel, controller)
  }

  #cc(channel: number, controller: number): Value {
    return this.#input(`cc ${channel} ${controller}`, () => {
      return new Value(this, 0, 127, (value) => this.send.cc(channel, controller, value))
    })
  }

  note(channel: number, note: number): MidiNote {
    checkChannel(channel)
    checkNote(note)
    return this.#note(channel, note)
  }

  #note(channel: number, note: number): Note {
    return this.#input(`note ${channel} ${note}`, () => {
      return new Note(this, 0, 127, (value) => this.send.note(channel, note, value))
    })
  }

  pitchBend(channel: number): MidiValue {
    checkChannel(channel)
    return this.#bend(channel)
  }

  #bend(channel: number): Value {
    return this.#input(`bend ${channel}`, () => {
      return new Value(this, 8192, 16383, (value) => this.send.pitchBend(channel, value))
    })
  }

  #input<T extends Value>(key: string, make: () => T): T {
    const known = this.#inputs.get(key)
    if (known) return known as T
    const made = make()
    this.#inputs.set(key, made)
    return made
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
        this.#cc(message.channel, message.controller).receive(message.value, again)
        break
      case 'pitchBend':
        this.#bend(message.channel).receive(message.value, again)
        break
      case 'noteOn':
        this.#note(message.channel, message.note).receive(message.velocity, again)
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
    for (const input of this.#inputs.values()) {
      if (connected) input.refreshFeedback()
      else input.letGo()
    }
  }
}

/** The most bytes that a message can have. */
const LONGEST = 10_000

/** Something that a device sends. */
class Value extends State<number> implements MidiValue {
  readonly device: Device
  /** The highest number that is sent or received. */
  readonly highest: number
  /** Tells the device about it. */
  readonly send: (value: number) => void
  readonly #bindings = new Set<Binding>()

  constructor(device: Device, initial: number, highest: number, send: (value: number) => void) {
    super(toLevel(initial, highest))
    this.device = device
    this.highest = highest
    this.send = send
  }

  receive(value: number, again: boolean): void {
    this.put(toLevel(value, this.highest))
    for (const binding of this.#bindings) {
      if (again) binding.know(value)
      else binding.receive(value)
    }
  }

  /** The device has gone, so nobody will let go of what is held. */
  letGo(): void {
    for (const binding of this.#bindings) binding.letGo()
  }

  /** The device has come, and knows nothing. */
  refreshFeedback(): void {
    for (const binding of this.#bindings) binding.refreshFeedback()
  }

  bind(
    control: Fader | Encoder | Button | TriggerButton,
    options: { feedback?: boolean | MidiFeedback } = {},
  ): () => void {
    const binding = new Binding(this, control, options.feedback ?? false)
    this.#bindings.add(binding)
    if (options.feedback) feedback.add(binding)
    return () => {
      this.#bindings.delete(binding)
      feedback.delete(binding)
      binding.letGo()
    }
  }
}

class Note extends Value implements MidiNote {
  readonly #presses = new Presses<[number]>()

  override receive(velocity: number, again: boolean): void {
    const held = this.latest() > 0
    super.receive(velocity, again)
    if (again) return
    if (velocity > 0) this.#presses.press(this.latest())
    else if (held) this.#presses.release()
  }

  override letGo(): void {
    this.receive(0, false)
    super.letGo()
  }

  onPress(callback: (velocity: number) => unknown): () => void {
    return this.#presses.onPress(callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.onRelease(callback)
  }
}

/** Those that tell devices about controls. */
const feedback = new Set<Binding>()

onFrameEnd(() => {
  for (const binding of feedback) binding.sendFeedback()
})

/** While a fader is moved by hand, for this many seconds, its motor is left alone. */
const HAND_TIME = 0.2

/** Has a device operate a control. */
class Binding {
  readonly #input: Value
  readonly #control: NumberControl | SwitchButton | EventButton
  readonly #feedback: MidiFeedback
  /** Whether a button is held. */
  #held: boolean
  /** When a fader was last moved by hand. */
  #moved = -Infinity
  /** What the device shows. Nothing if that is not known. */
  #shown: number | undefined

  constructor(input: Value, control: unknown, feedback: boolean | MidiFeedback) {
    const isNumber = control instanceof NumberControl
    if (!isNumber && !(control instanceof SwitchButton) && !(control instanceof EventButton)) {
      throw new TypeError(
        `bind() needs a fader, an encoder or a button, not ${bridge().inspect(control)}`,
      )
    }
    if (isNumber && !control.range) {
      throw new TypeError(
        `bind() needs an encoder that has a range, and '${control.label}' has none`,
      )
    }
    if (feedback && control instanceof EventButton) {
      throw new TypeError(`'${control.label}' is never on, so there is no feedback for it`)
    }
    if (typeof feedback === 'object') {
      checkInteger(feedback.on, 'feedback.on', 0, 127)
      checkInteger(feedback.off, 'feedback.off', 0, 127)
    }
    this.#input = input
    this.#control = control
    this.#feedback = typeof feedback === 'object' ? feedback : { on: 127, off: 0 }
    // It may be held while code is loaded.
    this.#held = this.#isPressed(fromLevel(input.latest(), input.highest))
  }

  #isPressed(value: number): boolean {
    return value > (this.#input instanceof Note ? 0 : this.#input.highest / 2)
  }

  /** Other code has received this. */
  know(value: number): void {
    this.#held = this.#isPressed(value)
  }

  receive(value: number): void {
    const control = this.#control
    if (control instanceof NumberControl) {
      control.move(toLevel(value, this.#input.highest))
      this.#shown = value
      this.#moved = frameTime()
      return
    }
    // Devices often change the light themselves.
    this.#shown = undefined
    const pressed = this.#isPressed(value)
    if (pressed === this.#held) return
    this.#held = pressed
    if (pressed) control.press()
    else control.release()
  }

  letGo(): void {
    if (this.#held && !(this.#control instanceof NumberControl)) this.receive(0)
  }

  refreshFeedback(): void {
    this.#shown = undefined
  }

  sendFeedback(): void {
    const { device, highest, send } = this.#input
    if (!device.connected.latest()) return
    const value = this.#value(highest)
    if (value === undefined || value === this.#shown) return
    this.#shown = value
    send(value)
  }

  /** What the device is to show. Nothing if it is to be left alone. */
  #value(highest: number): number | undefined {
    const control = this.#control
    if (control instanceof SwitchButton) {
      return control.latest() ? this.#feedback.on : this.#feedback.off
    }
    if (control instanceof EventButton || frameTime() - this.#moved < HAND_TIME) return undefined
    return fromLevel(control.level(), highest)
  }
}

function checkChannel(channel: number): void {
  checkInteger(channel, 'A MIDI channel', 1, 16)
}

function checkController(controller: number): void {
  checkInteger(controller, 'A controller', 0, 127)
}

function checkNote(note: number): void {
  checkInteger(note, 'A note', 0, 127)
}

/** From 0 to 1. What has a middle is exactly 0.5 there. */
function toLevel(value: number, highest: number): number {
  if (highest === 127) return value / highest
  const middle = (highest + 1) / 2
  return value <= middle ? value / middle / 2 : 0.5 + (value - middle) / (highest - middle) / 2
}

function fromLevel(level: number, highest: number): number {
  if (highest === 127) return Math.round(level * highest)
  const middle = (highest + 1) / 2
  return Math.round(
    level <= 0.5 ? level * 2 * middle : middle + (level * 2 - 1) * (highest - middle),
  )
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
