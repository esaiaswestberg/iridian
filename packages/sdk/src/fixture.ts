import { bridge, checkInteger, checkNumber, clamp } from './bridge'
import {
  definitionNumber,
  type ChannelSpec,
  type FixtureDefinition,
  type ModeOf,
} from './definition'
import { rawChannel, type RawChannel } from './universe'

/** What an attribute's value means, by the attribute's name. */
export interface Attributes {
  /** Intensity, from 0 to 1. */
  dimmer: Attribute
}

export type AttributeName = keyof Attributes

/** Something about a fixture that can be changed, such as its intensity. */
export interface Attribute {
  set(value: number): void
}

type ChannelOf<D extends FixtureDefinition, M extends ModeOf<D>> = D['modes'][M][number]

type AttributesOf<Channel> = Channel extends { readonly attribute: infer A extends AttributeName }
  ? A
  : never

/** What a mode is if none is given: the only one there is. */
type DefaultMode<D extends FixtureDefinition> = IsUnion<ModeOf<D>> extends true ? never : ModeOf<D>

type IsUnion<T, U = T> = T extends unknown ? ([U] extends [T] ? false : true) : never

/** A fixture in the rig, with the attributes that its mode has. */
export type Fixture<
  D extends FixtureDefinition = FixtureDefinition,
  M extends ModeOf<D> = ModeOf<D>,
> = {
  readonly id: string
  /**
   * One of the fixture's channels, for what its attributes do not cover. Raw values win over
   * attributes.
   *
   * @param channel Its number within the fixture, from 1, or its name.
   */
  raw(channel: number | ChannelOf<D, M>['name']): RawChannel
} & Pick<Attributes, AttributesOf<ChannelOf<D, M>>>

export type FixtureOptions<D extends FixtureDefinition, M extends ModeOf<D> = ModeOf<D>> = {
  /** Identifies the fixture. Every fixture needs a different one, and it should stay the same. */
  id: string
} & PatchOptions &
  ModeOption<D, M>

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
  const channels = definition.modes[mode] ?? []
  bridge().declareFixture(id, number, { universe, address, mode })

  const attributes: Partial<Attributes> = {}
  for (const { attribute } of channels) {
    if (attribute === 'dimmer') attributes[attribute] ??= scalar(id, attribute)
  }
  const raw = (channel: number | string) => {
    const number = typeof channel === 'string' ? channelNumber(id, channels, channel) : channel
    checkInteger(number, `A channel of fixture '${id}'`, 1, channels.length)
    return rawChannel({ type: 'fixtureChannel', fixture: id, channel: number })
  }
  return { id, raw, ...attributes } as unknown as Fixture<D, M>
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

function scalar(fixture: string, attribute: AttributeName): Attribute {
  const target = bridge().target({ type: 'attribute', fixture, attribute })
  return {
    set(value) {
      checkNumber(value, `The ${attribute} of fixture '${fixture}'`)
      bridge().setValue(target, clamp(value, 0, 1))
    },
  }
}
