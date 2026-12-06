import {
  bridge,
  checkInteger,
  checkNumber,
  clamp,
  type ChannelSpec as DeclaredChannel,
} from './bridge'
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

/** One channel of a fixture. */
export interface ChannelSpec {
  readonly name: string
  /** The attribute that sets this channel. */
  readonly attribute?: AttributeName
  /** The channel's value, from 0 to 255, when nothing sets it. */
  readonly default?: number
}

/** A type of fixture. Create one with {@link defineFixture}. */
export interface FixtureDefinition {
  readonly name: string
  readonly manufacturer: string
  /** The channels of each mode, in order. */
  readonly modes: { readonly [mode: string]: readonly ChannelSpec[] }
}

export type ModeOf<D extends FixtureDefinition> = keyof D['modes'] & string

type ChannelNameOf<D extends FixtureDefinition> = D['modes'][ModeOf<D>][number]['name']

type AttributesOf<Channel> = Channel extends { readonly attribute: infer A extends AttributeName }
  ? A
  : never

/** A fixture in the rig, with the attributes that its definition has. */
export type Fixture<D extends FixtureDefinition = FixtureDefinition> = {
  readonly id: string
  /**
   * One of the fixture's channels, for what its attributes do not cover. Raw values win over
   * attributes.
   *
   * @param channel Its number within the fixture, from 1, or its name.
   */
  raw(channel: number | ChannelNameOf<D>): RawChannel
} & Pick<Attributes, AttributesOf<D['modes'][ModeOf<D>][number]>>

export interface FixtureOptions<D extends FixtureDefinition> {
  /** Identifies the fixture. Every fixture needs a different one, and it should stay the same. */
  id: string
  /** From 1. */
  universe: number
  /** The fixture's first channel, from 1 to 512. */
  address: number
  /** Can be left out if the fixture has only one mode. */
  mode?: ModeOf<D>
}

/** Describes a type of fixture. */
export function defineFixture<const D extends FixtureDefinition>(definition: D): D {
  return definition
}

/**
 * Adds a fixture to the rig:
 *
 * ```ts
 * const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })
 * front.dimmer.set(0.5)
 * ```
 */
export function fixture<D extends FixtureDefinition>(
  definition: D,
  options: FixtureOptions<D>,
): Fixture<D> {
  const { id, universe, address } = options
  if (typeof id !== 'string') {
    throw new TypeError(`A fixture's id must be a string, not ${bridge().inspect(id)}`)
  }
  checkNumber(universe, `The universe of fixture '${id}'`)
  checkNumber(address, `The address of fixture '${id}'`)
  const channels = channelsOf(definition, options)
  bridge().declareFixture(id, { universe, address, channels })

  const attributes: Partial<Attributes> = {}
  for (const { attribute } of channels) {
    if (attribute) attributes[attribute] ??= scalar(id, attribute)
  }
  const raw = (channel: number | string) => {
    const number = typeof channel === 'string' ? channelNumber(id, channels, channel) : channel
    checkInteger(number, `A channel of fixture '${id}'`, 1, channels.length)
    return rawChannel({ type: 'fixtureChannel', fixture: id, channel: number })
  }
  return { id, raw, ...attributes } as Fixture<D>
}

function channelsOf<D extends FixtureDefinition>(
  { name, modes }: D,
  { id, mode }: FixtureOptions<D>,
): readonly ChannelSpec[] & readonly DeclaredChannel[] {
  const names = Object.keys(modes)
  const chosen = mode ?? (names.length === 1 ? names[0] : undefined)
  const channels = chosen !== undefined && Object.hasOwn(modes, chosen) ? modes[chosen] : undefined
  if (!channels) {
    const problem = mode === undefined ? 'needs a mode' : `has no mode '${mode}'`
    throw new Error(`Fixture '${id}' ${problem}. ${name} has: ${names.join(', ')}`)
  }
  return channels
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
