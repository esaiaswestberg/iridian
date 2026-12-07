import {
  attributeNames,
  FixtureAttribute,
  type AttributeName,
  type Attributes,
  type AttributesOf,
} from './attribute'
import { bridge, checkInteger, checkNumber } from './bridge'
import {
  definitionNumber,
  type ChannelSpec,
  type FixtureDefinition,
  type ModeOf,
} from './definition'
import { rawChannel, type RawChannel } from './universe'
import { add, rotate, vector, type Vector, type VectorInput } from './vector'

/** What all fixtures have in common. */
export interface AnyFixture {
  readonly id: string
  /** The name for people, which is the id unless another was given. */
  readonly name: string
  readonly definition: FixtureDefinition
  readonly mode: string
  readonly universe: number
  /** The fixture's first channel, from 1. */
  readonly address: number
  /** In metres. See the guide on the stage for the directions. */
  readonly position: Vector
  /** In degrees, around its own Y axis, then X, then Z. */
  readonly rotation: Vector
  readonly tags: readonly string[]
  /**
   * Where a point of the fixture is on the stage.
   *
   * @param point In metres from the fixture's position, before it is rotated. A fixture that is not
   *   rotated hangs pointing down, with its front to the audience.
   */
  toWorld(point: VectorInput): Vector
  /** Whether the fixture has an attribute. */
  has<A extends AttributeName>(attribute: A): this is Pick<Attributes, A>
  /**
   * One of the fixture's channels, for what its attributes do not cover. Raw values win over
   * attributes.
   *
   * @param channel Its number within the fixture, from 1.
   */
  raw(channel: number): RawChannel
}

type ChannelOf<D extends FixtureDefinition, M extends ModeOf<D>> = D['modes'][M][number]

/** A fixture in the rig, with the attributes that its mode has. */
export type Fixture<
  D extends FixtureDefinition = FixtureDefinition,
  M extends ModeOf<D> = ModeOf<D>,
> = AnyFixture & {
  readonly definition: D
  readonly mode: M
  /**
   * One of the fixture's channels, for what its attributes do not cover. Raw values win over
   * attributes.
   *
   * @param channel Its number within the fixture, from 1, or its name.
   */
  raw(channel: number | ChannelOf<D, M>['name']): RawChannel
} & AttributesOf<ChannelOf<D, M>>

/** What a mode is if none is given: the only one there is. */
type DefaultMode<D extends FixtureDefinition> = IsUnion<ModeOf<D>> extends true ? never : ModeOf<D>

type IsUnion<T, U = T> = T extends unknown ? ([U] extends [T] ? false : true) : never

export type FixtureOptions<D extends FixtureDefinition, M extends ModeOf<D> = ModeOf<D>> = {
  /** Identifies the fixture. Every fixture needs a different one, and it should stay the same. */
  id: string
  /** A name for people. Defaults to the id. */
  name?: string
  /** `[x, y, z]` in metres: to the audience's right, up, and towards the audience. */
  position?: VectorInput
  /** `[x, y, z]` in degrees, around its own Y axis, then X, then Z. */
  rotation?: VectorInput
  /** For selecting it along with others. */
  tags?: readonly string[]
  /**
   * How white emitters are used along with coloured ones. `'extract'` has them replace the white part
   * of a colour, which is the default. `'add'` has them add to it, which makes it brighter and paler.
   * With `'off'`, they are only used by `color.with()`.
   */
  white?: WhiteStrategy
  /** Whether it turns the other way, such as because it hangs the other way around. */
  invertPan?: boolean
  invertTilt?: boolean
} & PatchOptions &
  ModeOption<D, M>

export type WhiteStrategy = 'extract' | 'add' | 'off'

/** Where the fixture is. */
export type PatchOptions =
  | {
      /** From 1. */
      universe: number
      /** The fixture's first channel, from 1 to 512. */
      address: number
      patch?: never
    }
  | {
      /** The universe and the first channel, such as `'1.101'`. */
      patch: `${number}.${number}`
      universe?: never
      address?: never
    }

type ModeOption<D extends FixtureDefinition, M extends ModeOf<D>> =
  IsUnion<ModeOf<D>> extends true
    ? {
        /** One of the modes that the definition has. */
        mode: M
      }
    : {
        /** Can be left out, as the fixture has only one. */
        mode?: M
      }

/**
 * Adds a fixture to the rig:
 *
 * ```ts
 * const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })
 * front.dimmer.set(0.5)
 * ```
 */
export function fixture<D extends FixtureDefinition, M extends ModeOf<D> = DefaultMode<D>>(
  definition: D,
  options: FixtureOptions<D, M>,
): Fixture<D, M> {
  const { id } = options
  if (typeof id !== 'string') {
    throw new TypeError(`A fixture's id must be a string, not ${bridge().inspect(id)}`)
  }
  const { universe, address } = patchOf(id, options)
  const number = definitionNumber(definition)
  const mode = modeOf(definition, id, options.mode)
  const { name = id, tags = [], white = 'extract', invertPan = false, invertTilt = false } = options
  if (!['extract', 'add', 'off'].includes(white)) {
    throw new TypeError(
      `The white of fixture '${id}' must be 'extract', 'add' or 'off', not ${bridge().inspect(white)}`,
    )
  }
  if (typeof name !== 'string') {
    throw new TypeError(`The name of fixture '${id}' must be a string`)
  }
  if (!Array.isArray(tags) || !tags.every((tag) => typeof tag === 'string')) {
    throw new TypeError(
      `The tags of fixture '${id}' must be a list of strings, not ${bridge().inspect(tags)}`,
    )
  }
  const position = vector(options.position ?? [0, 0, 0], `The position of fixture '${id}'`)
  const rotation = vector(options.rotation ?? [0, 0, 0], `The rotation of fixture '${id}'`)
  bridge().declareFixture(id, number, {
    name,
    universe,
    address,
    mode,
    position: [position.x, position.y, position.z],
    rotation: [rotation.x, rotation.y, rotation.z],
    tags,
    options: { white, invertPan: Boolean(invertPan), invertTilt: Boolean(invertTilt) },
  })

  const channels = definition.modes[mode] ?? []
  const names = attributeNames(channels)
  const result: AnyFixture = {
    id,
    name,
    definition,
    mode,
    universe,
    address,
    position,
    rotation,
    tags: [...tags],
    toWorld: (point) => add(position, rotate(vector(point, 'A point'), rotation)),
    has: (attribute): this is never => names.has(attribute),
    raw(channel: number | string) {
      const number = typeof channel === 'string' ? channelNumber(id, channels, channel) : channel
      checkInteger(number, `A channel of fixture '${id}'`, 1, channels.length)
      return rawChannel({ type: 'fixtureChannel', fixture: id, channel: number })
    },
  }
  const attributes: { [A in AttributeName]?: FixtureAttribute } = {}
  for (const name of names) attributes[name] = new FixtureAttribute(result, name, channels)
  return Object.assign(result, attributes) as unknown as Fixture<D, M>
}

function patchOf(id: string, options: PatchOptions): { universe: number; address: number } {
  const { universe, address, patch } = options
  if (patch !== undefined) {
    if (universe !== undefined || address !== undefined) {
      throw new Error(`Fixture '${id}' needs either a patch or a universe and an address, not both`)
    }
    const match = /^(\d+)\.(\d+)$/.exec(patch)
    if (!match) {
      throw new Error(
        `The patch of fixture '${id}' must be a universe and an address, such as '1.101', not ${bridge().inspect(patch)}`,
      )
    }
    return { universe: Number(match[1]), address: Number(match[2]) }
  }
  checkNumber(universe, `The universe of fixture '${id}'`)
  checkNumber(address, `The address of fixture '${id}'`)
  return { universe, address }
}

function modeOf({ name, modes }: FixtureDefinition, id: string, mode: string | undefined): string {
  const names = Object.keys(modes)
  const chosen = mode ?? (names.length === 1 ? names[0] : undefined)
  if (chosen === undefined || !names.includes(chosen)) {
    const problem = mode === undefined ? 'needs a mode' : `has no mode '${mode}'`
    throw new Error(`Fixture '${id}' ${problem}. ${name} has: ${names.join(', ')}`)
  }
  return chosen
}

function channelNumber(id: string, channels: readonly ChannelSpec[], name: string): number {
  const index = channels.findIndex((channel) => channel.name === name)
  if (index === -1) {
    const names = channels.map((channel) => `'${channel.name}'`).join(', ')
    throw new Error(`Fixture '${id}' has no channel '${name}', only ${names}`)
  }
  return index + 1
}
