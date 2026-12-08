import { bridge, insideIridian } from './bridge'
import type { Vector } from './vector'

/**
 * A type of fixture. Create one with {@link defineFixture}.
 *
 * Matches `FixtureDefinition` in crates/iridian-fixtures/src/definition.rs.
 */
export interface FixtureDefinition {
  readonly name: string
  readonly manufacturer: string
  readonly shape: Shape
  readonly physical?: Physical
  /** Wheels of filters or gobos, by a name that channels refer to. */
  readonly wheels?: { readonly [wheel: string]: readonly WheelSlot[] }
  /** Where the cells are, if the fixture has several that are controlled separately. */
  readonly cells?: CellLayout
  /** The channels of each mode, in order. */
  readonly modes: { readonly [mode: string]: readonly ChannelSpec[] }
}

export type Shape =
  | 'par'
  | 'moving-head'
  | 'scanner'
  | 'bar'
  | 'strobe'
  | 'blinder'
  | 'hazer'
  | 'smoke'
  | 'dimmer'
  | 'other'

export interface Physical {
  /** In metres. */
  readonly dimensions?: readonly [width: number, height: number, depth: number]
  /** In kilograms. */
  readonly weight?: number
  /** In degrees. If it zooms, the narrowest and the widest. */
  readonly beamAngle?: number | readonly [min: number, max: number]
  /** How far it can pan from one end to the other, in degrees. */
  readonly panRange?: number
  /** How far it can tilt from one end to the other, in degrees. */
  readonly tiltRange?: number
  /** The exact colours of its light sources, for mixing colours accurately. */
  readonly emitters?: { readonly [E in EmitterName]?: Emitter }
  /**
   * The path of a glTF model. If it starts with `./` or `../`, it is from the file that calls
   * {@link defineFixture}, or else from the project.
   */
  readonly model?: string
}

/** The colour of a light source inside a fixture. */
export type EmitterName =
  'red' | 'green' | 'blue' | 'white' | 'warmWhite' | 'coolWhite' | 'amber' | 'lime' | 'uv'

/** The colour of a light source, as a wavelength or as CIE 1931 chromaticity. */
export type Emitter = {
  /** How bright it is at full, compared with the fixture's other emitters. */
  readonly luminance?: number
} & (
  | {
      /** The dominant wavelength, in nanometres. */
      readonly wavelength: number
    }
  | { readonly xy: readonly [x: number, y: number] }
)

export interface WheelSlot {
  readonly name: string
  /** The colour of the light that passes through it, such as `#ff8800`. */
  readonly color?: `#${string}`
}

/** Positions are in metres from the fixture's centre. */
export type CellLayout =
  | {
      /** A grid of cells, counted from left to right and then from top to bottom. */
      readonly columns: number
      /** Defaults to 1. */
      readonly rows?: number
      /** The distance between the centres of neighbouring cells. */
      readonly spacing: number
    }
  | { readonly positions: readonly (readonly [x: number, y: number, z: number])[] }

/** What a channel controls. */
export type AttributePath =
  | 'dimmer'
  | `color.${EmitterName | 'cyan' | 'magenta' | 'yellow' | 'wheel' | 'cto' | 'ctb'}`
  | 'pan'
  | 'tilt'
  | 'zoom'
  | 'focus'
  | 'iris'
  | 'frost'
  | 'strobe'
  | 'gobo'
  | 'prism'
  | 'prismRotation'
  | 'fog'
  | 'fan'
  | 'control'

/** One channel of a fixture. */
export interface ChannelSpec {
  readonly name: string
  /** What the channel controls. */
  readonly attribute?: AttributePath
  /** The cell that it belongs to, from 0, if it is not for the whole fixture. */
  readonly cell?: number
  /** The name of the channel with the lower 8 bits, if this one is 16-bit. */
  readonly fine?: string
  /** The channel's value, from 0 to 255, when nothing sets it. */
  readonly default?: number
  /** The channel's value for finding the fixture. */
  readonly highlight?: number
  /** The wheel it turns, by its name in `wheels`. */
  readonly wheel?: string
  /** What the values mean, in order, if the channel is not simply from nothing to full. */
  readonly ranges?: readonly ChannelRange[]
}

/** What some of a channel's values mean. */
export interface ChannelRange {
  /** The first and the last value. */
  readonly range: readonly [first: number, last: number]
  /**
   * A name, such as that of a wheel slot, or what the range goes from and to in the attribute's unit.
   * Leave it out for a range that is not used.
   */
  readonly value?: string | number | readonly [from: number, to: number]
  /** How fast a gobo shakes at the first and the last value, from 0 to 1. */
  readonly shake?: readonly [from: number, to: number]
  /** How long a control has to be held, in seconds. */
  readonly hold?: number
}

export type ModeOf<D extends FixtureDefinition> = keyof D['modes'] & string

/** The numbers that Iridian knows definitions by. */
const numbers = new WeakMap<FixtureDefinition, number>()

/**
 * Describes a type of fixture:
 *
 * ```ts
 * const Par = defineFixture({
 *   name: 'Par',
 *   manufacturer: 'Generic',
 *   shape: 'par',
 *   modes: {
 *     '2ch': [{ name: 'Dimmer', attribute: 'dimmer' }, { name: 'Macro' }],
 *   },
 * })
 * ```
 */
export function defineFixture<const D extends FixtureDefinition>(definition: D): D {
  // At once, so that errors are reported here and not where it is first used.
  if (insideIridian) definitionNumber(definition)
  return definition
}

export function definitionNumber(definition: FixtureDefinition): number {
  let number = numbers.get(definition)
  if (number === undefined) {
    number = bridge().defineFixture(JSON.stringify(definition) ?? '')
    numbers.set(definition, number)
  }
  return number
}

/** Where the cells of a fixture are, in metres from its centre. */
export function cellPositions({ cells }: FixtureDefinition): Vector[] {
  if (!cells) return []
  if ('positions' in cells) return cells.positions.map(([x, y, z]) => ({ x, y, z }))
  const { columns, rows = 1, spacing } = cells
  return Array.from({ length: columns * rows }, (_, i) => ({
    x: ((i % columns) - (columns - 1) / 2) * spacing,
    y: 0,
    // The top is what is up once the fixture is tilted to face the audience.
    z: ((rows - 1) / 2 - Math.floor(i / columns)) * spacing,
  }))
}
