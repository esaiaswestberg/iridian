/**
 * What is on the stage besides fixtures. It is only there to be seen: nothing of it is sent.
 */
import { bridge } from './bridge'
import { checkLoading } from './transport'
import { add, vector, type Vector, type VectorInput } from './vector'

/** What everything on the stage can have. */
export interface StageOptions {
  /** For people. */
  readonly name?: string | undefined
}

export interface FloorOptions extends StageOptions {
  /** From left to right, in metres. */
  readonly width: number
  /** From the front to the back, in metres. */
  readonly depth: number
  /** The middle of its front edge. Defaults to the origin. */
  readonly position?: VectorInput | undefined
}

export interface BoxOptions extends StageOptions {
  /** `[x, y, z]` of the middle of its bottom, in metres. */
  readonly position: VectorInput
  /** `[x, y, z]` in degrees, around its own Y axis, then X, then Z. */
  readonly rotation?: VectorInput | undefined
  /** Width, height and depth, in metres. */
  readonly size: VectorInput
}

export interface ScreenOptions extends StageOptions {
  /** `[x, y, z]` of its middle, in metres. */
  readonly position: VectorInput
  /** `[x, y, z]` in degrees, around its own Y axis, then X, then Z. It faces the audience by default. */
  readonly rotation?: VectorInput | undefined
  /** Width and height, in metres. */
  readonly size: readonly [width: number, height: number]
}

export interface ModelOptions extends StageOptions {
  /** `[x, y, z]` of the model's origin, in metres. */
  readonly position?: VectorInput | undefined
  /** `[x, y, z]` in degrees, around its own Y axis, then X, then Z. */
  readonly rotation?: VectorInput | undefined
  /** How many metres the model's unit is: 1 by default, or 0.001 if it is in millimetres. */
  readonly scale?: number | undefined
  /** Which of the model's axes points up: `'y'` by default, or `'z'` as in many CAD programs. */
  readonly up?: 'y' | 'z' | undefined
}

/** How trusses look from their ends. */
const profiles = {
  'box-30': 0.29,
  'box-40': 0.39,
  'triangle-30': 0.29,
  'ladder-30': 0.29,
  pipe: 0.05,
}

/** How a truss looks from its end: its shape, and its size in centimetres. A pipe is 5 cm thick. */
export type TrussProfile = keyof typeof profiles

export interface TrussOptions extends StageOptions {
  /** `[x, y, z]` of its ends, in metres. */
  readonly from: VectorInput
  readonly to: VectorInput
  /** Defaults to `'box-30'`. */
  readonly profile?: TrussProfile | undefined
}

export interface Truss {
  readonly from: Vector
  readonly to: Vector
  readonly profile: TrussProfile
  /** In metres. */
  readonly length: number
  /**
   * A place to hang a fixture:
   *
   * ```ts
   * fixture(Spot, { id: 'spot', patch: '1.1', on: front.at(0.5) })
   * ```
   *
   * @param along How far along the truss it is, from 0 to 1.
   */
  at(along: number): Mount
}

/** The space that a clamp takes, in metres. */
const CLAMP = 0.1

/** A place on a truss. */
export class Mount {
  readonly truss: Truss
  /** In the middle of the truss. */
  readonly position: Vector

  /** @internal */
  constructor(truss: Truss, position: Vector) {
    this.truss = truss
    this.position = position
  }

  /**
   * Where the middle of a fixture is that hangs here.
   *
   * @internal
   */
  hang(height: number): Vector {
    const { from, to, profile } = this.truss
    const distance = profiles[profile] / 2 + CLAMP + height / 2
    const sideways = Math.hypot(to.x - from.x, to.z - from.z)
    // On an upright truss, it is in front.
    return Math.abs(to.y - from.y) > sideways * 3
      ? add(this.position, { x: 0, y: 0, z: distance })
      : add(this.position, { x: 0, y: -distance, z: 0 })
  }
}

/**
 * A floor. It goes from the origin to the back, unless it is given a position:
 *
 * ```ts
 * stage.floor({ width: 12, depth: 8 })
 * ```
 */
export function floor({ width, depth, position = [0, 0, 0], name }: FloorOptions): void {
  const size = sizes([width, depth], 2, 'The width and depth of a floor')
  const place = list(vector(position, 'The position of a floor'))
  declare({ type: 'floor', name, position: place, size })
}

/** A platform, such as a riser for drums. */
export function deck(options: BoxOptions): void {
  block('deck', options)
}

/** Anything that is about as large as a box, such as a speaker. */
export function box(options: BoxOptions): void {
  block('box', options)
}

function block(type: 'deck' | 'box', { position, rotation = [0, 0, 0], size, name }: BoxOptions) {
  declare({
    type,
    name,
    position: list(vector(position, `The position of a ${type}`)),
    rotation: list(vector(rotation, `The rotation of a ${type}`)),
    size: sizes(list(vector(size, `The size of a ${type}`)), 3, `The size of a ${type}`),
  })
}

/** A screen, such as an LED wall. */
export function screen({ position, rotation = [0, 0, 0], size, name }: ScreenOptions): void {
  declare({
    type: 'screen',
    name,
    position: list(vector(position, 'The position of a screen')),
    rotation: list(vector(rotation, 'The rotation of a screen')),
    size: sizes(size, 2, 'The size of a screen'),
  })
}

/**
 * A truss that fixtures can hang from:
 *
 * ```ts
 * const front = truss({ from: [-6, 6, 1], to: [6, 6, 1] })
 * fixture(Spot, { id: 'spot', patch: '1.1', on: front.at(0.25) })
 * ```
 */
export function truss(options: TrussOptions): Truss {
  const { profile = 'box-30', name } = options
  const from = vector(options.from, 'The start of a truss')
  const to = vector(options.to, 'The end of a truss')
  if (!Object.hasOwn(profiles, profile)) {
    const names = Object.keys(profiles).map((name) => `'${name}'`)
    throw new TypeError(
      `The profile of a truss must be one of ${names.join(', ')}, not ${bridge().inspect(profile)}`,
    )
  }
  const length = Math.hypot(to.x - from.x, to.y - from.y, to.z - from.z)
  if (length < 0.01 || length > LARGEST) {
    throw new RangeError(`A truss must be from 0.01 to ${LARGEST} metres long, not ${length}`)
  }
  declare({ type: 'truss', name, from: list(from), to: list(to), profile })
  const result: Truss = {
    from,
    to,
    profile,
    length,
    at(along) {
      if (typeof along !== 'number' || !(along >= 0 && along <= 1)) {
        throw new RangeError(
          `A place on a truss must be from 0 to 1, not ${bridge().inspect(along)}`,
        )
      }
      const between = (a: number, b: number) => a + (b - a) * along
      const { x, y, z } = from
      return new Mount(result, { x: between(x, to.x), y: between(y, to.y), z: between(z, to.z) })
    },
  }
  return result
}

/**
 * A 3D model, such as of a venue. It can be a glTF file, which is `.glb` or `.gltf`, or an OBJ file:
 *
 * ```ts
 * model('assets/venue.glb', { position: [0, 0, 5] })
 * ```
 *
 * @param file Its path, from the project.
 */
export function model(file: string, options: ModelOptions = {}): void {
  const { position = [0, 0, 0], rotation = [0, 0, 0], scale = 1, up = 'y', name } = options
  if (typeof file !== 'string' || file === '') {
    throw new TypeError(`A model must be the path of a file, not ${bridge().inspect(file)}`)
  }
  if (typeof scale !== 'number' || !(scale > 0 && scale <= LARGEST)) {
    throw new RangeError(
      `The scale of a model must be above 0 and up to ${LARGEST}, not ${bridge().inspect(scale)}`,
    )
  }
  if (!['y', 'z'].includes(up)) {
    throw new TypeError(
      `The axis of a model that is up must be 'y' or 'z', not ${bridge().inspect(up)}`,
    )
  }
  declare({
    type: 'model',
    name,
    file,
    position: list(vector(position, 'The position of a model')),
    rotation: list(vector(rotation, 'The rotation of a model')),
    scale,
    up,
  })
}

/** All of it in one place, such as `stage.floor()`. */
export const stage = { floor, deck, truss, box, screen, model }

/** In metres. */
const LARGEST = 1000

/** Matches `StageElement` in crates/iridian-core/src/stage.rs. */
export type StageElement = { name?: string | undefined } & (
  | { type: 'floor'; position: Triple; size: readonly number[] }
  | { type: 'deck' | 'box' | 'screen'; position: Triple; rotation: Triple; size: readonly number[] }
  | {
      type: 'model'
      file: string
      position: Triple
      rotation: Triple
      scale: number
      up: 'y' | 'z'
    }
  | { type: 'truss'; from: Triple; to: Triple; profile: TrussProfile }
)

type Triple = readonly [number, number, number]

function declare(element: StageElement): void {
  const { name } = element
  if (name !== undefined && typeof name !== 'string') {
    throw new TypeError(`The name of a ${element.type} must be a string`)
  }
  checkLoading('The stage')
  bridge().declareStage(element)
}

function list({ x, y, z }: Vector): Triple {
  return [x, y, z]
}

/** Checks lengths. */
function sizes(input: readonly number[], count: number, what: string): readonly number[] {
  const isRight = (size: unknown) => typeof size === 'number' && size > 0 && size <= LARGEST
  // Not everyone has their code type-checked.
  const given = Array.isArray(input) ? (input as readonly unknown[]) : []
  if (given.length !== count || !given.every(isRight)) {
    const numbers = count === 2 ? 'two' : 'three'
    throw new RangeError(
      `${what} must be ${numbers} lengths of up to ${LARGEST} metres, not ${bridge().inspect(input)}`,
    )
  }
  return input
}
