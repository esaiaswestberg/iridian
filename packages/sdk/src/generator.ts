import { ownerNumber } from './owner'
import type { AttributeName, Codec, GroupPlace, Receiver } from './attribute'
import {
  bridge,
  checkInteger,
  checkNumber,
  type GeneratorSpec,
  type NumberSpec,
  type OperandSpec,
  type Owner,
  type PhaseSpec,
  type WaveName,
} from './bridge'
import type { AnyFixture } from './fixture'
import { assign, assignLater, functionOf, Source } from './frame'
import type { FixtureSet } from './group'
import { newParameter, type NumberInput, Parameter } from './parameter'
import { clockOf, isActive } from './playback'
import { Readable, type Signal } from './signal'

declare const valueType: unique symbol

/**
 * A value that changes by itself, such as `sine({ beats: 2 })`. Attributes can be set to it. Iridian
 * computes it, so it keeps running whatever the code does.
 */
export interface Generator<T> {
  /** Only for types. */
  readonly [valueType]: T
  /**
   * Has each fixture a bit behind the one before, so that it moves across them:
   *
   * ```ts
   * washes.dimmer.set(sine({ beats: 2 }).fan(washes.leftToRight()))
   * ```
   *
   * @param order The fixtures or cells in the order that it moves in. Otherwise, it is that of what is
   *   being set.
   * @param amount How many cycles there are across all of them. Defaults to 1.
   */
  fan(order: FixtureSet<AnyFixture>, amount?: NumberInput): Generator<T>
  fan(amount?: NumberInput): Generator<T>
  /** Is ahead by a number of cycles, such as 0.25. */
  offset(cycles: NumberInput): Generator<T>
  /** Runs backwards. */
  reverse(): Generator<T>
  /** Maps numbers from 0 to 1 to others. */
  scale(this: Generator<number>, low: NumberInput, high: NumberInput): Generator<number>
  /** Only sets every so many fixtures, starting with the first. The others are left as they are. */
  every(count: number): Generator<T>
  /** Treats so many fixtures in a row as one. */
  blocks(size: number): Generator<T>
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
  key: () => string
  /** What sets it. */
  owner: Owner
  place: GroupPlace
  /** The id of the fixture or cell, and of the fixture that it is part of. */
  ids: readonly [string, string]
}

/** What a generator does, before operators change it. */
interface Leaf {
  /** For error messages, such as `sine()`. */
  readonly name: string
  readonly shape:
    | { type: 'wave'; wave: WaveName; duty: NumberInput; from: unknown; to: unknown }
    | { type: 'steps'; steps: readonly unknown[] }
    | { type: 'custom'; source: Source<unknown, GeneratorContext> }
  readonly options: GeneratorOptions
}

/** What operators do to a generator. */
interface Changes {
  readonly phase: readonly Phase[]
  readonly scale: readonly (readonly [NumberInput, NumberInput])[]
  /** What its places are in, instead of in what is being set. */
  readonly order?: Order
  readonly places: readonly { type: 'every' | 'blocks'; count: number }[]
}

type Phase =
  { type: 'fan'; amount: NumberInput } | { type: 'offset'; by: NumberInput } | { type: 'reverse' }

/** Where fixtures are in some order. */
interface Order {
  placeOf(id: string): GroupPlace | undefined
}

export class OwnGenerator<T> implements Generator<T> {
  declare readonly [valueType]: T
  readonly #leaf: Leaf
  readonly #changes: Changes
  /** The first target, by what sets it. */
  readonly #keys = new Map<string, string>()
  /** The numbers that it has, by what they depend on. */
  readonly #compiled = new Map<string, number>()

  constructor(leaf: Leaf, changes: Changes = { phase: [], scale: [], places: [] }) {
    this.#leaf = leaf
    this.#changes = changes
  }

  #with(changes: Partial<Changes>): OwnGenerator<T> {
    return new OwnGenerator(this.#leaf, { ...this.#changes, ...changes })
  }

  #shifted(phase: Phase): OwnGenerator<T> {
    return this.#with({ phase: [...this.#changes.phase, phase] })
  }

  fan(first?: FixtureSet<AnyFixture> | NumberInput, second?: NumberInput): OwnGenerator<T> {
    const isOrder = typeof first === 'object' && 'placeOf' in first
    const amount = (isOrder ? second : (first as NumberInput | undefined)) ?? 1
    checkInput(amount, 'fan()')
    const result = this.#shifted({ type: 'fan', amount })
    return isOrder ? result.#with({ order: first as unknown as Order }) : result
  }

  offset(cycles: NumberInput): OwnGenerator<T> {
    checkInput(cycles, 'offset()')
    return this.#shifted({ type: 'offset', by: cycles })
  }

  reverse(): OwnGenerator<T> {
    return this.#shifted({ type: 'reverse' })
  }

  scale(low: NumberInput, high: NumberInput): OwnGenerator<number> {
    checkInput(low, 'scale()')
    checkInput(high, 'scale()')
    const scale = [...this.#changes.scale, [low, high] as const]
    return new OwnGenerator<number>(this.#leaf, { ...this.#changes, scale })
  }

  every(count: number): OwnGenerator<T> {
    checkInteger(count, 'The number for every()', 1, 1e6)
    return this.#with({ places: [...this.#changes.places, { type: 'every', count }] })
  }

  blocks(size: number): OwnGenerator<T> {
    checkInteger(size, 'The size for blocks()', 1, 1e6)
    return this.#with({ places: [...this.#changes.places, { type: 'blocks', count: size }] })
  }

  /** Where a target is for this. Nothing if it is left out. */
  #place({ place, ids, what }: Destination): GroupPlace | undefined {
    const { order, places } = this.#changes
    const found = order ? (order.placeOf(ids[0]) ?? order.placeOf(ids[1])) : place
    if (!found) {
      throw new Error(`${what} is not among those that ${this.#leaf.name} is fanned across`)
    }
    let { index, count } = found
    for (const change of places) {
      if (change.type === 'every' && index % change.count !== 0) return undefined
      index = Math.floor(index / change.count)
      count = Math.ceil(count / change.count)
    }
    return { index, count }
  }

  /** Sets something to this. */
  assign(to: Destination): void {
    const { target } = to
    const { shape } = this.#leaf
    if (shape.type === 'custom') {
      this.#assignCustom(shape.source, to)
      return
    }
    // It is the same for all of a group, and takes long to find out.
    const compiled = `${ownerNumber(to.owner)} ${to.attribute} ${to.codec.key}`
    let generator = this.#compiled.get(compiled)
    if (generator === undefined) {
      const json = JSON.stringify(this.#compile(shape, to))
      generator = known.get(json) ?? bridge().generator(json)
      known.set(json, generator)
      this.#compiled.set(compiled, generator)
    }
    const number = generator
    assignLater(target, () => {
      const place = this.#place(to)
      if (place) bridge().setGenerator(target, number, place.index, place.count)
      return place !== undefined
    })
  }

  #assignCustom(source: Source<unknown, GeneratorContext>, to: Destination): void {
    const { target, codec, what, owner } = to
    const { phase, scale } = this.#changes
    const otherwise = functionOf(target)
    const compute = () => {
      const place = this.#place(to)
      if (!place) return LEFT_OUT
      const clock = clockOf(owner)
      let { beat } = clock
      for (const change of [...phase].reverse()) {
        if (change.type === 'fan') beat -= (place.index / place.count) * read(change.amount)
        else if (change.type === 'offset') beat += read(change.by)
        else beat = -beat
      }
      let value = source.compute?.({ time: clock.time, beat, ...place })
      for (const [low, high] of scale) {
        checkNumber(value, what)
        value = read(low) + (read(high) - read(low)) * value
      }
      return value
    }
    assign<unknown, unknown>(
      target,
      new Source<unknown, unknown>(compute, source.health),
      (value) => {
        if (value !== LEFT_OUT) codec.write(bridge(), target, value as never, what)
        else otherwise?.()
      },
      () => undefined,
      () => isActive(owner),
    )
  }

  #compile(
    shape: Exclude<Leaf['shape'], { type: 'custom' }>,
    { attribute, codec, what, key, owner }: Destination,
  ): GeneratorSpec {
    const { options, name } = this.#leaf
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
      phase: this.#changes.phase.map((change): PhaseSpec => {
        if (change.type === 'fan') return { ...change, amount: number(change.amount, 'fan()') }
        if (change.type === 'offset') return { ...change, by: number(change.by, 'offset()') }
        return change
      }),
      scale: this.#changes.scale.map(([low, high]) => [
        number(low, 'scale()'),
        number(high, 'scale()'),
      ]),
      key: '',
    }
    const { rate } = spec.clock
    if (!Object.values(rate).some((value) => typeof value === 'object')) return spec
    // All that it sets share the same clock.
    const ownerKey = JSON.stringify(owner)
    const shared = this.#keys.get(ownerKey) ?? key()
    this.#keys.set(ownerKey, shared)
    return { ...spec, key: shared }
  }
}

/** What a custom generator is for targets that it leaves out. */
const LEFT_OUT = Symbol('left out')

function checkInput(input: NumberInput, what: string): void {
  if (typeof input !== 'function' && !(input instanceof Readable)) {
    checkNumber(input, `The number for ${what}`)
  }
}

/** The value of a number, signal or function. */
function read(input: NumberInput): number {
  if (typeof input === 'function') return input()
  return typeof input === 'number' ? input : input.value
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

function wave(
  wave: WaveName,
  options: WaveOptions<unknown>,
  duty: NumberInput = 0.5,
): OwnGenerator<never> {
  const name = `${wave}()`
  checkOptions(options, name)
  const { from, to, ...rest } = options
  return new OwnGenerator({
    name,
    shape: { type: 'wave', wave, duty, from, to },
    options: rest,
  })
}

function checkOptions(options: unknown, name: string): void {
  if (typeof options !== 'object' || options === null) {
    throw new TypeError(
      `${name} needs options, such as { beats: 2 }, not ${bridge().inspect(options)}`,
    )
  }
}

/** Goes up and down smoothly, starting at the lowest value. */
export function sine(options?: GeneratorOptions): Generator<never>
export function sine<const T>(options: WaveOptions<T>): Generator<T>
export function sine(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('sine', options)
}

/** Goes up and down at the same speed, starting at the lowest value. */
export function triangle(options?: GeneratorOptions): Generator<never>
export function triangle<const T>(options: WaveOptions<T>): Generator<T>
export function triangle(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('triangle', options)
}

/** Goes up, and starts again from the lowest value. */
export function ramp(options?: GeneratorOptions): Generator<never>
export function ramp<const T>(options: WaveOptions<T>): Generator<T>
export function ramp(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('ramp', options)
}

/** Goes down, and starts again from the highest value. */
export function saw(options?: GeneratorOptions): Generator<never>
export function saw<const T>(options: WaveOptions<T>): Generator<T>
export function saw(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('saw', options)
}

interface Duty {
  /** For how much of a cycle it has its highest value, from 0 to 1. Defaults to 0.5. */
  duty?: NumberInput
}

export type SquareOptions<T> = WaveOptions<T> & Duty

/** Has its highest value at first, and then its lowest. */
export function square(options?: GeneratorOptions & Duty): Generator<never>
export function square<const T>(options: SquareOptions<T>): Generator<T>
export function square({ duty, ...options }: SquareOptions<unknown> = {}): Generator<never> {
  return wave('square', options, duty)
}

/** Has another value in every cycle, and for every fixture. */
export function random(options?: GeneratorOptions): Generator<never>
export function random<const T>(options: WaveOptions<T>): Generator<T>
export function random(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('random', options)
}

/** Moves between random values smoothly. It does so in another way for every fixture. */
export function noise(options?: GeneratorOptions): Generator<never>
export function noise<const T>(options: WaveOptions<T>): Generator<T>
export function noise(options: WaveOptions<unknown> = {}): Generator<never> {
  return wave('noise', options)
}

/**
 * Takes turns between some values:
 *
 * ```ts
 * wash.color.set(steps(['red', 'white', 'blue'], { beats: 2 }))
 * ```
 *
 * @param options How long each value lasts. A beat, unless something else is said.
 */
export function steps<const T>(
  values: readonly (T | Signal<T>)[],
  options: GeneratorOptions = {},
): Generator<T> {
  checkOptions(options, 'steps()')
  if (!Array.isArray(values) || values.length === 0) {
    throw new TypeError(
      `steps() needs a list of values, such as [0, 1], not ${bridge().inspect(values)}`,
    )
  }
  return new OwnGenerator<T>({
    name: 'steps()',
    shape: { type: 'steps', steps: [...(values as readonly unknown[])] },
    options,
  })
}

/** What a custom generator can use. */
export interface GeneratorContext {
  /** In seconds. */
  readonly time: number
  /** How many beats there have been. */
  readonly beat: number
  /** The fixture's place in what is being set, from 0. */
  readonly index: number
  /** How many places there are. */
  readonly count: number
}

/**
 * Makes a generator from a function, which is called in every frame for every fixture:
 *
 * ```ts
 * const pulse = gen(({ beat, index, count }) => ((beat + index / count) % 1 < 0.1 ? 1 : 0))
 * ```
 */
export function gen<T>(compute: (context: GeneratorContext) => T): Generator<T> {
  if (typeof compute !== 'function') {
    throw new TypeError(`gen() needs a function, not ${bridge().inspect(compute)}`)
  }
  return new OwnGenerator<T>({
    name: 'gen()',
    shape: { type: 'custom', source: new Source<unknown, GeneratorContext>(compute) },
    options: {},
  })
}
