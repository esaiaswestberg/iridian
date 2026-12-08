import {
  allAttributes,
  attributeNames,
  CellsAttribute,
  OwnAttribute,
  type AttributeName,
  type Attributes,
  type AttributesOf,
  type SettableAttribute,
} from './attribute'
import { bridge, checkInteger, checkNumber } from './bridge'
import {
  cellPositions,
  definitionNumber,
  type ChannelSpec,
  type FixtureDefinition,
  type ModeOf,
} from './definition'
import { addToRig } from './rig'
import { Mount } from './stage'
import { rawChannel, type RawChannel } from './universe'
import { add, rotate, vector, type Vector, type VectorInput } from './vector'

/** Any fixture or cell. */
export interface AnyFixture extends FixtureBase {
  /** The parts of it that are controlled separately, such as the pixels of a bar. */
  readonly cells: readonly AnyFixture[]
}

/** What all fixtures have in common, apart from that. */
export interface FixtureBase {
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
> = FixtureBase & {
  readonly definition: D
  readonly mode: M
  /**
   * One of the fixture's channels, for what its attributes do not cover. Raw values win over
   * attributes.
   *
   * @param channel Its number within the fixture, from 1, or its name.
   */
  raw(channel: number | ChannelOf<D, M>['name']): RawChannel
  readonly cells: CellsOf<CellChannel<ChannelOf<D, M>>>
} & AttributesOf<ChannelOf<D, M>>

/** A part of a fixture that is controlled separately. It can be used like a fixture. */
export type Cell<Channel> = FixtureBase & { readonly cells: readonly [] } & AttributesOf<Channel>

type CellChannel<Channel> = Channel extends { readonly cell: number } ? Channel : never

type CellsOf<Channel> = [Channel] extends [never] ? readonly [] : readonly Cell<Channel>[]

/** What a mode is if none is given: the only one there is. */
type DefaultMode<D extends FixtureDefinition> = IsUnion<ModeOf<D>> extends true ? never : ModeOf<D>

type IsUnion<T, U = T> = T extends unknown ? ([U] extends [T] ? false : true) : never

export type FixtureOptions<D extends FixtureDefinition, M extends ModeOf<D> = ModeOf<D>> = {
  /** Identifies the fixture. Every fixture needs a different one, and it should stay the same. */
  id: string
  /** A name for people. Defaults to the id. */
  name?: string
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
} & PlaceOptions &
  PatchOptions &
  ModeOption<D, M>

export type WhiteStrategy = 'extract' | 'add' | 'off'

/** Where the fixture is on the stage. */
export type PlaceOptions =
  | {
      /** `[x, y, z]` in metres: to the audience's right, up, and towards the audience. */
      position?: VectorInput
      on?: never
    }
  | {
      /** A place on a truss to hang it from, such as `front.at(0.25)`. */
      on: Mount
      position?: never
    }

/** Which channels the fixture has. */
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
  const position = placeOf(id, definition, options)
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
  const about = { definition, mode, universe, rotation, tags: [...tags] }
  const place = (point: Vector) => add(position, rotate(point, rotation))

  const cells: AnyFixture[] = []
  const positions = cellPositions(definition)
  const hasDimmer = attributeNames(channels.filter((c) => c.cell === undefined)).has('dimmer')
  for (const cell of new Set(channels.map((channel) => channel.cell).sort(byNumber))) {
    if (cell === undefined) continue
    cells.push(
      makePart({
        ...about,
        id: `${id}.cells[${cell}]`,
        name: `${name} ${cell + 1}`,
        address: address + channels.findIndex((channel) => channel.cell === cell),
        position: place(positions[cell] ?? ORIGIN),
        cells: [],
        fixture: id,
        cell,
        channels,
        // They are lit, so that the fixture's own dimmer is all that is needed.
        dimmer: hasDimmer ? 1 : 0,
      }),
    )
  }
  const result = makePart({
    ...about,
    id,
    name,
    address,
    position,
    cells,
    fixture: id,
    channels,
    dimmer: 0,
  })
  addToRig(result)
  return result as unknown as Fixture<D, M>
}

const ORIGIN: Vector = { x: 0, y: 0, z: 0 }

const byNumber = (a: number | undefined, b: number | undefined) => (a ?? -1) - (b ?? -1)

type PartOptions = Omit<AnyFixture, 'toWorld' | 'has' | 'raw'> & {
  /** The id of the fixture that it is or belongs to. */
  fixture: string
  cell?: number
  /** Those of the whole fixture. */
  channels: readonly ChannelSpec[]
  /** The level of the dimmer if nothing sets it. */
  dimmer: number
}

/** Makes a fixture or a cell. */
function makePart({ fixture, cell, channels, dimmer, ...about }: PartOptions): AnyFixture {
  const { id, position, rotation, cells } = about
  const own = channels.filter((channel) => channel.cell === cell)
  // All of a fixture's channels can be reached through it.
  const reachable = cell === undefined ? channels : own
  const ownNames = attributeNames(own)
  const names = new Set(ownNames)
  if (cells.length > 0) {
    for (const name of allAttributes) if (cells.some((cell) => cell.has(name))) names.add(name)
  }
  const part: AnyFixture = {
    ...about,
    toWorld: (point) => add(position, rotate(vector(point, 'A point'), rotation)),
    has: (attribute): this is never => names.has(attribute),
    raw(channel: number | string) {
      const number = typeof channel === 'string' ? channelNumber(id, reachable, channel) : channel
      checkInteger(number, `A channel of fixture '${id}'`, 1, reachable.length)
      const index = channels.indexOf(reachable[number - 1] as ChannelSpec)
      return rawChannel({ type: 'fixtureChannel', fixture, channel: index + 1 })
    },
  }

  const attributes: { [A in AttributeName]?: SettableAttribute } = {}
  for (const name of names) {
    const parts: SettableAttribute[] = []
    if (ownNames.has(name)) {
      const address = { fixture, ...(cell !== undefined && { cell }), attribute: name }
      const initial = name === 'dimmer' ? dimmer : undefined
      parts.push(new OwnAttribute(part, address, own, initial))
    }
    // The fixture's own dimmer is enough.
    if (name !== 'dimmer' || parts.length === 0) {
      for (const cell of cells) {
        if (cell.has(name)) parts.push(cell[name] as SettableAttribute)
      }
    }
    attributes[name] =
      parts.length === 1 && parts[0] && cells.length === 0
        ? parts[0]
        : new CellsAttribute(part, parts)
  }
  return Object.assign(part, attributes)
}

/** What hangs from a truss is this high if its definition does not say, in metres. */
const HEIGHT = 0.4

function placeOf(
  id: string,
  { physical }: FixtureDefinition,
  { position, on }: PlaceOptions,
): Vector {
  if (on === undefined) return vector(position ?? ORIGIN, `The position of fixture '${id}'`)
  if (position !== undefined) {
    throw new Error(`Fixture '${id}' needs either a position or something that it is on, not both`)
  }
  if (!(on instanceof Mount)) {
    throw new TypeError(
      `What fixture '${id}' is on must be a place on a truss, such as front.at(0.5), not ${bridge().inspect(on)}`,
    )
  }
  return on.hang(physical?.dimensions?.[1] ?? HEIGHT)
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
