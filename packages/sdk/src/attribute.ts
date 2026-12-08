import { type Bridge, bridge, checkNumber, clamp, type Owner } from './bridge'
import { color, Color, emitterNames, type ColorInput } from './color'
import type { ChannelSpec, EmitterName, FixtureDefinition } from './definition'
import type { AnyFixture } from './fixture'
import { assign, once, Source, unassign } from './frame'
import { type Generator, OwnGenerator } from './generator'
import type { Layer } from './layer'
import { clockOf, isActive } from './playback'
import { ownerNumber } from './owner'
import { recording } from './recording'
import type { Signal } from './signal'

/** What a function that sets an attribute in every frame can use. */
export interface FrameContext {
  /** In seconds, since the project was opened. Saving does not reset it. */
  readonly time: number
  /** How many beats there have been, at the tempo. */
  readonly beat: number
  /** The fixture's place in the group that is being set, from 0. */
  readonly index: number
  /** How many places there are in the group. */
  readonly count: number
  /** The fixture that is being set. */
  readonly fixture: AnyFixture
}

/** Where a value is set. */
export interface SetOptions {
  /** The layer, or its name. Defaults to `'base'`. */
  layer?: Layer | string
}

/** How a value is released. */
export interface ReleaseOptions extends SetOptions {
  /** How long the value takes to fade out, in seconds. Defaults to 0. */
  fade?: number
}

/** What an attribute can be set to. */
export type AttributeInput<In> = In | Signal<In> | ((frame: FrameContext) => In) | Generator<In>

/** Something about a fixture that can be changed, such as its intensity. */
export interface Attribute<In, Out = In> {
  /**
   * Sets the attribute to a value, to that of a signal, to a generator, or to what a function
   * returns in every frame:
   *
   * ```ts
   * wash.dimmer.set(0.5)
   * wash.dimmer.set(({ time }) => Math.sin(time) / 2 + 0.5)
   * wash.dimmer.set(master)
   * wash.dimmer.set(sine({ beats: 2 }))
   * wash.dimmer.set(1, { layer: 'fx' })
   * ```
   */
  set(value: AttributeInput<In>, options?: SetOptions): void
  /** Takes back what was set in a layer, so that what is below shows. */
  release(options?: ReleaseOptions): void
  /** The value that is being sent. */
  readonly output: Out
}

export type StrobeValue = number | 'open' | 'closed'

/** A gobo by its name or its number, from 0, and how fast it shakes, from 0 to 1. */
export type GoboInput<Name extends string = string> =
  Name | number | { readonly slot: Name | number; readonly shake: number }

/**
 * All attributes there are. A fixture has those that its mode has channels for.
 *
 * The type parameters are the names of gobos, prisms and control actions.
 */
export interface Attributes<
  Gobo extends string = string,
  Prism extends string = string,
  Action extends string = string,
> {
  /** Intensity, from 0 to 1. */
  readonly dimmer: Attribute<number>
  /** A colour, such as `'red'`, `'#ff8800'`, `rgb(1, 0.5, 0)` or `kelvin(3200)`. */
  readonly color: Attribute<ColorInput, Color>
  /** Degrees from the middle. */
  readonly pan: Attribute<number>
  /** Degrees from the middle. */
  readonly tilt: Attribute<number>
  /** The angle of the beam, in degrees. */
  readonly zoom: Attribute<number>
  /** From 0 to 1. */
  readonly focus: Attribute<number>
  /** From 0 to 1. */
  readonly iris: Attribute<number>
  /** From 0 to 1. */
  readonly frost: Attribute<number>
  /** Flashes per second, `'open'` or `'closed'`. */
  readonly strobe: Attribute<StrobeValue>
  /** A gobo by its name or its number, from 0. */
  readonly gobo: Attribute<GoboInput<Gobo>, Gobo>
  /** A prism by its name or its number, from 0. */
  readonly prism: Attribute<Prism | number, Prism>
  /** Speed and direction, from -1 to 1. */
  readonly prismRotation: Attribute<number>
  /** How much fog is made, from 0 to 1. */
  readonly fog: Attribute<number>
  /** The speed of the fan, from 0 to 1. */
  readonly fan: Attribute<number>
  /** Does something, such as `'reset'`, when it changes to it. `null` is nothing. */
  readonly control: Attribute<Action | null>
}

export type AttributeName = keyof Attributes

export const allAttributes: readonly AttributeName[] = [
  'dimmer',
  'color',
  'pan',
  'tilt',
  'zoom',
  'focus',
  'iris',
  'frost',
  'strobe',
  'gobo',
  'prism',
  'prismRotation',
  'fog',
  'fan',
  'control',
]

/** The names that a channel's ranges have. */
type NameOf<C, A extends AttributeName> = C extends {
  readonly attribute: A
  readonly ranges: readonly (infer Range)[]
}
  ? Range extends { readonly value: infer Name extends string }
    ? Name
    : never
  : never

type NamesOfChannels<C> =
  | (C extends { readonly attribute: `color.${string}` }
      ? 'color'
      : C extends { readonly attribute: infer A extends AttributeName }
        ? A
        : never)
  // Without a dimmer, these are used to make one.
  | (C extends { readonly attribute: `color.${Exclude<EmitterName, 'uv'>}` } ? 'dimmer' : never)
  | ('closed' extends NameOf<C, 'strobe'> ? 'dimmer' : never)

/** The attributes of a fixture that has certain channels. */
export type AttributesOf<C> = Pick<
  Attributes<NameOf<C, 'gobo'>, NameOf<C, 'prism'>, NameOf<C, 'control'>>,
  NamesOfChannels<C>
>

/** What receives the values of attributes. */
export type Receiver = Pick<Bridge, 'setValue' | 'setColor' | 'setEmitter'>

/** How the values of an attribute are sent to Iridian and back. */
export interface Codec<In, Out> {
  /** The same for all that do the same. */
  key: string
  /** Throws if the value is wrong. `what` describes the attribute. */
  write(to: Receiver, target: number, value: In, what: string): void
  /** See `op_output` in crates/iridian-script/src/ops.rs. */
  read(numbers: readonly number[]): Out
  /** The value if nothing sets it. */
  initial: Out
}

// Matches ops.rs.
const OPEN = -1
const CLOSED = -2

function number(min: number, max: number, initial = 0): Codec<number, number> {
  return {
    key: `${min} ${max}`,
    write(to, target, value, what) {
      checkNumber(value, what)
      to.setValue(target, clamp(value, min, max))
    },
    read: ([value = initial]) => value,
    initial,
  }
}

// As in crates/iridian-fixtures/src/mapper/mod.rs.
const PAN_RANGE = 540
const TILT_RANGE = 270

/** Degrees, up to half the range from the middle. */
function angle(range: number): Codec<number, number> {
  const codec = number(-range / 2, range / 2)
  let warned = false
  return {
    ...codec,
    write(to, target, value, what) {
      codec.write(to, target, value, what)
      if (Math.abs(value) > range / 2 && !warned) {
        // It may happen in every frame.
        warned = true
        console.warn(
          `${what} is ${value.toFixed(1)}°, but it only goes from ${-range / 2}° to ${range / 2}°`,
        )
      }
    },
  }
}

const colorCodec: Codec<ColorInput, Color> = {
  key: '',
  write(to, target, value) {
    const { red, green, blue, emitters } = color(value)
    to.setColor(target, red, green, blue)
    for (const name in emitters) {
      const level = emitters[name as EmitterName]
      if (level !== undefined) {
        to.setEmitter(target, emitterNames.indexOf(name as EmitterName), level)
      }
    }
  },
  read([red = 0, green = 0, blue = 0, ...levels]) {
    const known = emitterNames.map((name, i) => [name, levels[i] ?? NaN] as const)
    const set = known.filter(([, level]) => !Number.isNaN(level))
    return new Color(red, green, blue, Object.fromEntries(set))
  },
  initial: new Color(1, 1, 1),
}

const strobe: Codec<StrobeValue, StrobeValue> = {
  key: '',
  write(to, target, value, what) {
    if (value === 'open') return to.setValue(target, OPEN)
    if (value === 'closed') return to.setValue(target, CLOSED)
    if (typeof value === 'string') {
      throw new TypeError(`${what} must be a number, 'open' or 'closed', not '${value as string}'`)
    }
    checkNumber(value, what)
    to.setValue(target, Math.max(value, 0))
  },
  read([value = OPEN]) {
    return value === OPEN ? 'open' : value === CLOSED ? 'closed' : value
  },
  initial: 'open',
}

function slot(names: readonly string[]): Codec<GoboInput, string> {
  return {
    key: names.join('\n'),
    write(to, target, value, what) {
      const isObject = typeof value === 'object' && value !== null
      const slot = isObject ? value.slot : value
      const index = typeof slot === 'string' ? names.indexOf(slot) : slot
      if (!Number.isInteger(index) || index < 0 || index >= names.length) {
        throw new Error(
          `${what} must be ${oneOf(names)}, or a number from 0 to ${names.length - 1}, not ${bridge().inspect(slot)}`,
        )
      }
      if (!isObject) return to.setValue(target, index)
      checkNumber(value.shake, `The shake of ${what}`)
      to.setValue(target, index, clamp(value.shake, 0, 1))
    },
    read: ([index = 0]) => names[index] ?? '',
    initial: names[0] ?? '',
  }
}

function action(names: readonly string[]): Codec<string | null, string | null> {
  return {
    key: names.join('\n'),
    write(to, target, value, what) {
      const index = value === null ? -1 : names.indexOf(value)
      if (index === -1 && value !== null) {
        throw new Error(`${what} must be ${oneOf(names)}, or null, not ${bridge().inspect(value)}`)
      }
      to.setValue(target, index)
    },
    read: ([index = -1]) => names[index] ?? null,
    initial: null,
  }
}

function oneOf(names: readonly string[]): string {
  return names.map((name) => `'${name}'`).join(' or ')
}

/** The names of what an attribute can be set to. Iridian knows them by their position. */
function rangeNames(channels: readonly ChannelSpec[], attribute: AttributeName): string[] {
  const ranges = channels.find((channel) => channel.attribute === attribute)?.ranges ?? []
  const names = ranges.map((range) => range.value).filter((value) => typeof value === 'string')
  return [...new Set(names)]
}

function codecFor(
  attribute: AttributeName,
  channels: readonly ChannelSpec[],
  { physical }: FixtureDefinition,
): Codec<never, unknown> {
  switch (attribute) {
    case 'color':
      return colorCodec
    case 'strobe':
      return strobe
    case 'gobo':
      return slot(rangeNames(channels, 'gobo'))
    case 'prism':
      return slot(rangeNames(channels, 'prism'))
    case 'control':
      return action(rangeNames(channels, 'control'))
    case 'pan':
      return angle(physical?.panRange ?? PAN_RANGE)
    case 'tilt':
      return angle(physical?.tiltRange ?? TILT_RANGE)
    case 'zoom': {
      const angle = physical?.beamAngle
      return number(0, 360, typeof angle === 'object' ? angle[0] : angle)
    }
    case 'prismRotation':
      return number(-1, 1)
    default:
      return number(0, 1)
  }
}

/** The names of the attributes that a fixture with these channels has. */
export function attributeNames(channels: readonly ChannelSpec[]): Set<AttributeName> {
  const names = new Set<AttributeName>()
  for (const { attribute, ranges } of channels) {
    if (!attribute) continue
    const [name, part] = attribute.split('.') as [AttributeName, EmitterName | undefined]
    names.add(name)
    const emits = part !== undefined && part !== 'uv' && emitterNames.includes(part)
    const closes = name === 'strobe' && ranges?.some((range) => range.value === 'closed')
    if (emits || closes) names.add('dimmer')
  }
  return names
}

/** The place of a fixture in what is being set. */
export interface GroupPlace {
  readonly index: number
  readonly count: number
}

/** A value, or a function that returns one. */
export type AttributeSource = Source<unknown, FrameContext>

/** An attribute that can be set as part of a group. */
export interface SettableAttribute extends Attribute<unknown> {
  setAt(source: AttributeSource, place: GroupPlace, owner: Owner, fixture?: AnyFixture): void
}

const ALONE: GroupPlace = { index: 0, count: 1 }

/** What sets an attribute that is set with these options. */
export function ownerOf(options: SetOptions | undefined): Owner {
  const cue = recording()
  if (!cue) return layerOwner(options?.layer ?? 'base')
  return cue.ownerIn(options?.layer === undefined ? undefined : layerOwner(options.layer).name)
}

export function layerOwner(
  layer: NonNullable<SetOptions['layer']>,
): Extract<Owner, { type: 'layer' }> {
  const name = typeof layer === 'object' && (layer as unknown) !== null ? layer.name : layer
  if (typeof name !== 'string') {
    throw new TypeError(`A layer must be one or its name, not ${bridge().inspect(layer)}`)
  }
  return { type: 'layer', name }
}

/** How long to fade, in seconds. */
export function fadeOf(options: ReleaseOptions | undefined): number {
  const fade = options?.fade ?? 0
  checkNumber(fade, 'The fade time')
  return Math.max(fade, 0)
}

/** What has been set in each layer, as the numbers of targets. */
const layerTargets = new Map<string, Set<number>>()

/** Releases everything that code has set in a layer. */
export function releaseLayer(name: string, fade: number): void {
  for (const target of layerTargets.get(name) ?? []) unassign(target, Math.max(fade, 0))
  layerTargets.delete(name)
}

/** An attribute of a fixture or of a cell. */
export class OwnAttribute implements SettableAttribute {
  readonly #fixture: AnyFixture
  readonly #address: { fixture: string; cell?: number; attribute: AttributeName }
  readonly #codec: Codec<never, unknown>
  /** The numbers of its targets, by what sets them. */
  readonly #targets = new Map<number, number>()

  constructor(
    fixture: AnyFixture,
    address: { fixture: string; cell?: number; attribute: AttributeName },
    channels: readonly ChannelSpec[],
    initial?: unknown,
  ) {
    this.#fixture = fixture
    this.#address = address
    this.#codec = codecFor(address.attribute, channels, fixture.definition)
    if (initial !== undefined) this.#codec = { ...this.#codec, initial }
  }

  // Only when needed, as most attributes are never used.
  #target(owner: Owner): number {
    const number = ownerNumber(owner)
    let target = this.#targets.get(number)
    if (target === undefined) {
      const { fixture, cell = -1, attribute } = this.#address
      target = bridge().attributeTarget(number, fixture, cell, attribute)
      this.#targets.set(number, target)
    }
    return target
  }

  set(value: unknown, options?: SetOptions): void {
    this.setAt(new Source(value), ALONE, ownerOf(options))
  }

  setAt(source: AttributeSource, place: GroupPlace, owner: Owner, fixture = this.#fixture): void {
    if (recording()?.takesValues() === false) return
    const target = this.#target(owner)
    const what = `The ${this.#address.attribute} of fixture '${this.#fixture.id}'`
    if (owner.type === 'layer') {
      let targets = layerTargets.get(owner.name)
      if (!targets) layerTargets.set(owner.name, (targets = new Set()))
      targets.add(target)
    }
    recording()?.releases.delete(target)
    const generator = source.value
    if (generator instanceof OwnGenerator) {
      const { fixture, cell, attribute } = this.#address
      generator.assign({
        target,
        attribute,
        codec: this.#codec,
        what,
        key: () => `${JSON.stringify(owner)} ${fixture} ${cell ?? ''} ${attribute}`,
        owner,
        place,
        ids: [this.#fixture.id, fixture],
      })
      return
    }
    assign<unknown, FrameContext>(
      target,
      source,
      (value) => this.#codec.write(bridge(), target, value as never, what),
      () => {
        const { time, beat } = clockOf(owner)
        // The place may change, if fixtures are added to the group later.
        return { time, beat, index: place.index, count: place.count, fixture }
      },
      () => isActive(owner),
    )
  }

  release(options?: ReleaseOptions): void {
    const owner = ownerOf(options)
    const cue = recording()
    if (cue?.takesValues() === false) return
    cue?.release(this.#target(owner))
    const target = this.#targets.get(ownerNumber(owner))
    if (target !== undefined) unassign(target, fadeOf(options))
  }

  get output(): unknown {
    recording()?.onRead()
    const numbers = bridge().output(this.#target(layerOwner('base')))
    return numbers.length === 0 ? this.#codec.initial : this.#codec.read(numbers)
  }
}

/** An attribute of a fixture that its cells have, too, or instead. */
export class CellsAttribute implements SettableAttribute {
  readonly #fixture: AnyFixture
  /** There is at least one. */
  readonly #parts: readonly SettableAttribute[]

  constructor(fixture: AnyFixture, parts: readonly SettableAttribute[]) {
    this.#fixture = fixture
    this.#parts = parts
  }

  set(value: unknown, options?: SetOptions): void {
    this.setAt(new Source(value), ALONE, ownerOf(options))
  }

  setAt(source: AttributeSource, place: GroupPlace, owner: Owner, fixture = this.#fixture): void {
    const shared = once(source)
    bridge().fromHere(() => {
      for (const part of this.#parts) part.setAt(shared, place, owner, fixture)
    })
  }

  release(options?: ReleaseOptions): void {
    for (const part of this.#parts) part.release(options)
  }

  get output(): unknown {
    return this.#parts[0]?.output
  }
}
