import { Binding } from './binding'
import { bridge, checkNumber, clamp, type OscArg } from './bridge'
import { Callback } from './callback'
import type { Button, Encoder, Fader, TriggerButton } from './control'
import { later, onInput } from './input'
import { onGo } from './recording'
import { type Signal, State } from './signal'

/** What comes with an OSC message. `null` stands for what is not supported. */
export type OscValue = number | string | boolean | null

export interface OscMessage {
  readonly address: string
  readonly args: readonly OscValue[]
  /** Where it is from, such as `192.168.1.20:53000`. */
  readonly from: string
}

/** A number that is sent as a float, even if it is whole. */
export interface OscFloat {
  readonly float: number
}

export interface OscBindOptions {
  /**
   * Whether the last one to send to the address is told when the control changes. Defaults to
   * `true`. Can also be where to send that instead, such as `'192.168.1.20:9001'`.
   */
  feedback?: boolean | string
  /** The values that stand for both ends of a fader. Defaults to 0 and 1. */
  range?: readonly [number, number]
}

/** The first number that was sent to an address. `true` and `false` count as 1 and 0. */
export interface OscSignal extends Signal<number> {
  readonly address: string
  /** Has it move a control, or press a button. Returns a function that stops it. */
  bind(control: Fader | Encoder | Button | TriggerButton, options?: OscBindOptions): () => void
}

export interface Osc {
  /**
   * What is sent to an address, as a signal:
   *
   * ```ts
   * osc('/main/master').bind(master)
   * ```
   */
  (address: string): OscSignal
  /**
   * Calls a function with every message to an address. Returns a function that stops it.
   *
   * @param pattern `*` stands for anything up to the next slash, `?` for one letter, `[ab]` for one
   *   of these, and `{one,two}` for one of those.
   */
  on(pattern: string, callback: (message: OscMessage) => unknown): () => void
  /**
   * Sends a message.
   *
   * @param to Such as `192.168.1.20:53000`.
   * @param args Whole numbers are sent as such. See `osc.float`.
   */
  send(to: string, address: string, args?: readonly (number | string | boolean | OscFloat)[]): void
  /** Has `osc.send` send a number as a float, even if it is whole. */
  float(value: number): OscFloat
}

const signals = new Map<string, Address>()
const handlers = new Set<{
  pattern: RegExp
  callback: Callback<[OscMessage]>
}>()

onInput('osc', ({ address, args, from, again }) => {
  signals.get(address)?.receive(args, from, again)
  if (again) return
  for (const { pattern, callback } of handlers) {
    if (pattern.test(address)) later(() => callback.run(() => [{ address, args, from }]))
  }
})

class Float implements OscFloat {
  readonly float: number

  constructor(value: number) {
    checkNumber(value, 'A float')
    this.float = value
  }
}

/** Talks to other apps with Open Sound Control (OSC), such as TouchOSC and QLab. */
export const osc: Osc = Object.assign(
  (address: string): OscSignal => {
    checkAddress(address)
    if (/[*?[\]{}]/.test(address)) {
      throw new TypeError(`osc() needs one address, and '${address}' is several. Use osc.on()`)
    }
    const known = signals.get(address)
    if (known) return known
    const before = bridge().declareOsc(address)
    const signal = new Address(address)
    signals.set(address, signal)
    if (before) signal.receive(before.args, before.from, true)
    return signal
  },
  {
    on(pattern: string, callback: (message: OscMessage) => unknown): () => void {
      checkAddress(pattern)
      const handler = {
        pattern: toRegExp(pattern),
        callback: new Callback(callback, 'an osc.on handler'),
      }
      bridge().declareOsc(null)
      handlers.add(handler)
      return () => {
        if (handlers.delete(handler)) handler.callback.forget()
      }
    },
    send(
      to: string,
      address: string,
      args: readonly (number | string | boolean | OscFloat)[] = [],
    ): void {
      checkReceiver(to)
      checkAddress(address)
      if (!Array.isArray(args)) {
        throw new TypeError(`The arguments must be a list, not ${bridge().inspect(args)}`)
      }
      if (onGo(() => this.send(to, address, args))) return
      bridge().command({ type: 'osc', to, address, args: args.map(encode) })
    },
    float: (value: number): OscFloat => new Float(value),
  },
)

class Address extends State<number> implements OscSignal {
  readonly address: string
  /** Who has last sent to it. */
  #from: string | undefined
  readonly #bindings = new Map<Binding, readonly [number, number]>()

  constructor(address: string) {
    super(0)
    this.address = address
  }

  receive(args: readonly OscValue[], from: string, again: boolean): void {
    if (from !== this.#from) {
      this.#from = from
      for (const binding of this.#bindings.keys()) binding.refreshFeedback()
    }
    // Anyone can send anything, such as NaN.
    const first = args.find((arg) => Number.isFinite(arg) || typeof arg === 'boolean')
    if (first !== undefined) this.put(Number(first))
    for (const [binding, range] of this.#bindings) {
      const level = toLevel(this.latest(), range)
      const pressed = level >= 0.5
      if (again) {
        if (first !== undefined) binding.know(level, pressed)
      } else if (first !== undefined) binding.receive(level, pressed)
      else if (binding.isButton && args.length === 0) {
        // Some buttons only say that they were pressed.
        binding.receive(1, true)
        binding.receive(0, false)
      }
    }
  }

  bind(
    control: Fader | Encoder | Button | TriggerButton,
    { feedback = true, range = [0, 1] }: OscBindOptions = {},
  ): () => void {
    const [min, max] = range
    checkNumber(min, 'The start of a range')
    checkNumber(max, 'The end of a range')
    if (min === max) throw new RangeError('A range must have two different ends')
    if (typeof feedback === 'string') checkReceiver(feedback)
    const receiver = () => (typeof feedback === 'string' ? feedback : this.#from)
    const level = toLevel(this.latest(), range)
    const binding = new Binding(
      control,
      feedback === false
        ? undefined
        : {
            ready: () => receiver() !== undefined,
            encode: (value) => min + (max - min) * Number(value),
            send: (value) => {
              const to = receiver()
              if (to) osc.send(to, this.address, [osc.float(value)])
            },
          },
      this.#from === undefined ? undefined : { level, pressed: level >= 0.5 },
    )
    this.#bindings.set(binding, range)
    return () => {
      if (this.#bindings.delete(binding)) binding.end()
    }
  }
}

function toLevel(value: number, [min, max]: readonly [number, number]): number {
  return clamp((value - min) / (max - min), 0, 1)
}

function encode(arg: number | string | boolean | OscFloat): OscArg {
  if (typeof arg === 'string') return { type: 'text', value: arg }
  if (typeof arg === 'boolean') return { type: 'bool', value: arg }
  if (arg instanceof Float) return { type: 'float', value: arg.float }
  checkNumber(arg, 'What is sent')
  // Others do not fit.
  return (arg | 0) === arg ? { type: 'int', value: arg } : { type: 'float', value: arg }
}

function checkAddress(address: string): void {
  if (typeof address !== 'string' || !/^\/[^\s#]*$/.test(address)) {
    throw new TypeError(`An OSC address is like '/main/master', not ${bridge().inspect(address)}`)
  }
}

function checkReceiver(to: string): void {
  if (typeof to !== 'string' || !/^[^\s:/]+:\d{1,5}$/.test(to)) {
    throw new TypeError(
      `OSC is sent to an address like '192.168.1.20:53000', not ${bridge().inspect(to)}`,
    )
  }
}

/** What addresses have to look like that match a pattern. */
function toRegExp(pattern: string): RegExp {
  let source = ''
  let alternatives = false
  for (let i = 0; i < pattern.length; i++) {
    const letter = pattern.charAt(i)
    const end = letter === '[' ? pattern.indexOf(']', i) : -1
    if (end > i + 1) {
      const set = pattern.slice(i + 1, end).replace(/[\\^\]]/g, '\\$&')
      source += set.startsWith('!') ? `[^/${set.slice(1)}]` : `[${set}]`
      i = end
    } else if (letter === '*') source += '[^/]*'
    else if (letter === '?') source += '[^/]'
    else if (letter === '{' && pattern.includes('}', i)) {
      source += '(?:'
      alternatives = true
    } else if (letter === '}' && alternatives) {
      source += ')'
      alternatives = false
    } else if (letter === ',' && alternatives) source += '|'
    else source += letter.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&')
  }
  try {
    return new RegExp(`^${source}$`)
  } catch {
    throw new TypeError(`'${pattern}' is not a valid pattern`)
  }
}
