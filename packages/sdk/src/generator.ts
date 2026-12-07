import type { AttributeName, Codec, GroupPlace, Receiver } from './attribute'
import {
  bridge,
  checkNumber,
  type GeneratorSpec,
  type NumberSpec,
  type OperandSpec,
  type PhaseSpec,
  type WaveName,
} from './bridge'
import { assign, assignLater, Source } from './frame'
import { newParameter, type NumberInput, Parameter } from './parameter'
import { Readable, type Signal } from './signal'

declare const valueType: unique symbol

/**
 * A value that changes by itself, such as `sine({ beats: 2 })`. Attributes can be set to it. Iridian
 * computes it, so it keeps running whatever the code does.
 */
export interface Generator<T> {
  /** Only for types. */
  readonly [valueType]: T
}

/** How fast a generator is. One cycle per beat, unless something else is said. */
export interface GeneratorOptions {
  /** How many beats a cycle takes. */
  beats?: NumberInput
  /** A tempo of its own, in beats per minute. Otherwise, it follows `tempo`. */
  bpm?: NumberInput
  /** Cycles per second, instead of following beats. */
  hz?: NumberInput
}

export interface WaveOptions<T> extends GeneratorOptions {
  /** The lowest value. Defaults to 0, or black. */
  from?: T | Signal<T>
  /** The highest value. Defaults to 1, or white. */
  to?: T | Signal<T>
}

/** What is to be set to a generator. */
interface Destination {
  target: number
  attribute: AttributeName
  codec: Codec<never, unknown>
  /** For error messages. */
  what: string
  /** Identifies the target, also once the code is loaded again. */
  key: string
  /** Identifies what sets it. */
  owner: string
  place: GroupPlace
}

/** What a generator does, before operators change it. */
interface Leaf {
  /** For error messages, such as `sine()`. */
  readonly name: string
  readonly shape:
    | { type: 'wave'; wave: WaveName; duty: NumberInput; from: unknown; to: unknown }
    | { type: 'steps'; steps: readonly unknown[] }
  readonly options: GeneratorOptions
}

export class OwnGenerator<T> implements Generator<T> {
  declare readonly [valueType]: T
  readonly #leaf: Leaf
  readonly #phase: readonly PhaseSpec[] = []
  readonly #scale: readonly (readonly [NumberSpec, NumberSpec])[] = []
  /** The first target, by what sets it. */
  readonly #keys = new Map<string, string>()

  constructor(leaf: Leaf) {
    this.#leaf = leaf
  }

  /** Sets something to this. */
  assign(to: Destination): void {
    const json = JSON.stringify(this.#compile(to))
    let number = known.get(json)
    if (number === undefined) known.set(json, (number = bridge().generator(json)))
    const generator = number
    assignLater(to.target, () => {
      const { index, count } = to.place
      bridge().setGenerator(to.target, generator, index, count)
      return true
    })
  }

  #compile({ attribute, codec, what, key, owner }: Destination): GeneratorSpec {
    const { shape, options, name } = this.#leaf
    const { beats = 1, bpm, hz } = options
    const number = (input: NumberInput, option: string) =>
      numberSpec(input, `The ${option} of ${name}`)
    const operand = (value: unknown, otherwise?: unknown) =>
      operandSpec(value ?? otherwise, attribute, codec, what)
    const [first, last] = attribute === 'color' ? ['black', 'white'] : [0, 1]
    const spec: GeneratorSpec = {
      attribute,
      shape:
        shape.type === 'wave'
          ? {
              type: 'wave',
              wave: shape.wave,
              duty: number(shape.duty, 'duty'),
              from: operand(shape.from, first),
              to: operand(shape.to, last),
            }
          : { type: 'steps', steps: shape.steps.map((step) => operand(step)) },
      clock: {
        rate:
          hz !== undefined
            ? { type: 'hertz', hertz: number(hz, 'hz') }
            : bpm !== undefined
              ? { type: 'tempo', bpm: number(bpm, 'bpm'), beats: number(beats, 'beats') }
              : { type: 'beats', beats: number(beats, 'beats') },
        divide: shape.type === 'steps' ? shape.steps.length : 1,
      },
      phase: this.#phase,
      scale: this.#scale,
      key: '',
    }
    const { rate } = spec.clock
    if (!Object.values(rate).some((value) => typeof value === 'object')) return spec
    // All that it sets share the same clock.
    const shared = this.#keys.get(owner) ?? key
    this.#keys.set(owner, shared)
    return { ...spec, key: shared }
  }
}

/** The numbers of those that Iridian knows. */
const known = new Map<string, number>()

/** The parameters for signals and functions that are used as numbers. */
const numbers = new WeakMap<object, number>()

function numberSpec(input: NumberInput, what: string): NumberSpec {
  if (typeof input === 'object' || typeof input === 'function') {
    let number = numbers.get(input)
    if (number === undefined) {
      number = new Parameter(what, input, [-Number.MAX_VALUE, Number.MAX_VALUE]).number
      numbers.set(input, number)
    }
    return { parameter: number }
  }
  checkNumber(input, what)
  if (!Number.isFinite(input)) throw new RangeError(`${what} must not be ${input}`)
  return input
}

/** The parameters for signals that are used as values, by what they are used for. */
const values = new WeakMap<object, Map<string, number>>()

function operandSpec(
  value: unknown,
  attribute: AttributeName,
  codec: Codec<never, unknown>,
  what: string,
): OperandSpec {
  if (!(value instanceof Readable)) return record(value, codec, what)
  let parameters = values.get(value)
  if (!parameters) values.set(value, (parameters = new Map<string, number>()))
  const key = `${attribute} ${codec.key}`
  let parameter = parameters.get(key)
  if (parameter === undefined) {
    parameter = newParameter()
    parameters.set(key, parameter)
    const description = `what ${what.slice(0, 1).toLowerCase()}${what.slice(1)} is made from`
    const target = bridge().target({
      type: 'parameter',
      number: parameter,
      what: description,
      attribute,
    })
    assign<unknown, unknown>(
      target,
      new Source(value),
      (value) => codec.write(bridge(), target, value as never, what),
      () => undefined,
    )
  }
  return { parameter }
}

/** A value as it would be sent. */
function record(value: unknown, codec: Codec<never, unknown>, what: string): OperandSpec {
  let result: OperandSpec = { a: 0 }
  const receiver: Receiver = {
    setValue(_, a, b) {
      result = b === undefined ? { a } : { a, b }
    },
    setColor(_, ...color) {
      result = { color, emitters: [] }
    },
    setEmitter(_, emitter, level) {
      if ('emitters' in result) result.emitters.push([emitter, level])
    },
  }
  codec.write(receiver, 0, value as never, what)
  return result
}

function wave(wave: WaveName, options: WaveOptions<unknown>): OwnGenerator<never> {
  if (typeof options !== 'object' || options === null) {
    throw new TypeError(
      `${wave}() needs options, such as { beats: 2 }, not ${bridge().inspect(options)}`,
    )
  }
  const { from, to, ...rest } = options
  return new OwnGenerator({
    name: `${wave}()`,
    shape: { type: 'wave', wave, duty: 0.5, from, to },
    options: rest,
  })
}

/** Goes up and down smoothly, starting at the lowest value. */
export function sine(options?: GeneratorOptions): Generator<never>
export function sine<const T>(options: WaveOptions<T>): Generator<T>
export function sine(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('sine', options)
}
