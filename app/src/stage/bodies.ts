import { type Box3, Matrix4, Vector3 } from 'three'
import type { SceneFixture, Shape, Vector } from '../core'
import { type Joint, joints } from './models'

/** What bodies are made of. Both are a metre in size, and a can stands upright. */
export type Primitive = 'box' | 'can'

/** A piece of a fixture's body. */
export interface Part {
  primitive: Primitive
  joint: Joint
  /** Where it is, and how large, before its joint turns. */
  matrix: Matrix4
}

/** Where light comes out of. */
export interface Lens {
  primitive: Primitive
  joint: Joint
  /** The middle of it. Light goes down from here. */
  position: Vector3
  /** Across and along, in metres. */
  size: [number, number]
}

/** The model of a fixture. */
export interface FixtureModel {
  /** How large what turns along with each joint is, before it turns. */
  bounds: Partial<Record<Joint, Box3>>
  /** Where light comes out, if it says so. */
  lens: { joint: Joint; position: Vector3; width: number } | undefined
}

/** What a fixture looks like, around its position. It hangs, and points down. */
export interface Body {
  parts: Part[]
  /** One for each of its lights. */
  lenses: Lens[]
}

/** Width, height and depth, of those that do not say. */
const sizes: Record<Shape, Vector> = {
  par: [0.26, 0.3, 0.26],
  'moving-head': [0.36, 0.5, 0.28],
  scanner: [0.26, 0.2, 0.6],
  bar: [1, 0.1, 0.1],
  strobe: [0.46, 0.14, 0.24],
  blinder: [0.46, 0.2, 0.24],
  hazer: [0.36, 0.3, 0.5],
  smoke: [0.3, 0.25, 0.5],
  dimmer: [0.26, 0.4, 0.26],
  other: [0.3, 0.3, 0.3],
}

/** Those that look like their model. The light of cells comes out of a plane. */
export function lensesOf(fixture: SceneFixture, { bounds, lens }: FixtureModel): Lens[] {
  // What turns the most is where light comes out of, if it does not say.
  const joint = lens?.joint ?? joints.findLast((joint) => bounds[joint]) ?? 'base'
  const box = bounds[joint]
  const size = box ? Math.min(box.max.x - box.min.x, box.max.z - box.min.z) * 0.8 : 0.1
  const middle = lens?.position ?? new Vector3(0, box?.min.y ?? 0, 0)
  const cell = cellSize(fixture)
  return fixture.lights.map((number): Lens => {
    const at = number === null ? undefined : fixture.cells[number]
    const [x, y, z] = at?.position ?? [middle.x, 0, middle.z]
    const across = at ? cell : makesLight(fixture) ? (lens?.width ?? size) : 0
    const position = new Vector3(x, y + middle.y - LENS / 2, z)
    return { primitive: at ? 'box' : 'can', joint, position, size: [across, across] }
  })
}

function makesLight({ shape }: SceneFixture) {
  return shape !== 'hazer' && shape !== 'smoke'
}

/** How thick what light comes out of is. */
const LENS = 0.01

export function bodyOf(fixture: SceneFixture): Body {
  const size = sizeOf(fixture)
  const parts: Part[] = []
  const add = (primitive: Primitive, joint: Joint, at: Vector, scale: Vector) => {
    const matrix = new Matrix4().makeTranslation(...at).scale(new Vector3(...scale))
    parts.push({ primitive, joint, matrix })
  }
  const [width, height, depth] = size
  // Where most light comes out of, if that is not a whole side of it.
  let joint: Joint = 'base'
  let face = -height / 2
  let opening: Pick<Lens, 'primitive' | 'size'> = {
    primitive: 'box',
    size: [width * 0.85, depth * 0.85],
  }

  if (fixture.shape === 'moving-head' || (fixture.shape === 'other' && fixture.tilt)) {
    // Its position is where the axes cross, in the middle of the head.
    joint = 'head'
    const head = Math.min(width * 0.62, depth)
    const reach = height * 0.36
    const arm = width * 0.12
    face = -reach
    opening = { primitive: 'can', size: [head * 0.82, head * 0.82] }
    add('box', 'base', [0, height * 0.54, 0], [width, height * 0.2, depth])
    add('box', 'yoke', [0, height * 0.4, 0], [width, height * 0.08, depth * 0.5])
    for (const side of [-1, 1]) {
      const x = (side * (width - arm)) / 2
      add('box', 'yoke', [x, height * 0.16, 0], [arm, height * 0.48, depth * 0.5])
    }
    add('can', 'head', [0, -reach * 0.2, 0], [head, reach * 1.6, head])
  } else if (fixture.shape === 'scanner') {
    // Its position is where the mirror is, in front of it.
    add('box', 'base', [0, 0, -depth * 0.6], [width, height, depth * 0.8])
    joint = 'head'
    face = 0
    opening = { primitive: 'box', size: [width * 0.5, width * 0.5] }
    add('box', 'base', [0, height * 0.45, -depth * 0.1], [0.06, height * 0.1, depth * 0.3])
    add('box', 'yoke', [0, height * 0.2, 0], [0.03, height * 0.4, 0.03])
  } else if (fixture.shape === 'par' || fixture.shape === 'dimmer') {
    const can = Math.min(width, depth)
    opening = { primitive: 'can', size: [can * 0.8, can * 0.8] }
    add('can', 'base', [0, -height * 0.1, 0], [can * 0.9, height * 0.8, can * 0.9])
    // The bracket that it hangs from.
    for (const side of [-1, 1]) {
      add('box', 'base', [side * width * 0.48, height * 0.2, 0], [0.02, height * 0.6, 0.04])
    }
    add('box', 'base', [0, height * 0.5, 0], [width, 0.02, 0.04])
  } else if (fixture.shape === 'hazer' || fixture.shape === 'smoke') {
    add('box', 'base', [0, 0, 0], size)
    // What it blows out of, at the front.
    add('box', 'base', [0, height * 0.1, depth / 2], [width * 0.5, height * 0.4, 0.06])
    add('box', 'base', [0, height * 0.54, 0], [width * 0.5, 0.02, 0.04])
  } else {
    add('box', 'base', [0, 0, 0], size)
  }

  const cell = cellSize(fixture)
  const lenses = fixture.lights.map((number): Lens => {
    const at = number === null ? undefined : fixture.cells[number]
    if (!at) return { ...opening, joint, position: new Vector3(0, face - LENS / 2, 0) }
    const [x, y, z] = at.position
    const position = new Vector3(x, y + face - LENS / 2, z)
    return { primitive: 'box', joint, position, size: [cell, cell] }
  })
  if (makesLight(fixture)) return { parts, lenses }
  return { parts, lenses: lenses.map((lens) => ({ ...lens, size: [0, 0] })) }
}

/** The matrix of a lens before its joint turns. */
export function lensMatrix({ position, size: [x, z] }: Lens) {
  return new Matrix4().makeTranslation(position).scale(new Vector3(x || 1e-6, LENS, z || 1e-6))
}

/** Width, height and depth, in metres. */
export function sizeOf(fixture: SceneFixture): Vector {
  if (fixture.dimensions) return fixture.dimensions
  const [width, height, depth] = sizes[fixture.shape]
  if (fixture.cells.length === 0) return [width, height, depth]
  // As large as it takes for the cells.
  const cell = cellSize(fixture) * 1.3
  const along = (axis: 0 | 2) => {
    const positions = fixture.cells.map(({ position }) => Math.abs(position[axis]))
    return 2 * Math.max(...positions) + cell
  }
  return [along(0), height, Math.max(along(2), 0.06)]
}

/** How large cells are, as they do not say: a bit less than they are apart. */
export function cellSize({ cells }: SceneFixture) {
  const [first, second] = cells
  if (!first || !second) return 0.1
  const distance = new Vector3(...first.position).distanceTo(new Vector3(...second.position))
  return Math.min(Math.max(distance * 0.75, 0.01), 0.25)
}
