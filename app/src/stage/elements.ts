import {
  type Box3,
  BoxGeometry,
  type BufferGeometry,
  CylinderGeometry,
  EdgesGeometry,
  Group,
  InstancedMesh,
  LineBasicMaterial,
  LineSegments,
  type Material,
  Matrix4,
  Mesh,
  MeshLambertMaterial,
  Quaternion,
  Vector3,
} from 'three'
import type { StageElement, StageModel, TrussProfile, Vector } from '../core'
import { type Model, disposeModel, fetchModel, showThrough } from './models'
import { rotation } from './pose'
import type { Blockers } from './shadows'

/** Where the tubes along a truss are, as seen from its end, and how thick they are. */
const profiles: Record<TrussProfile, { tubes: [number, number][]; thickness: number }> = {
  'box-30': { tubes: square(0.12), thickness: 0.05 },
  'box-40': { tubes: square(0.17), thickness: 0.05 },
  'triangle-30': {
    tubes: [
      [-0.12, 0.08],
      [0.12, 0.08],
      [0, -0.12],
    ],
    thickness: 0.05,
  },
  'ladder-30': {
    tubes: [
      [0, 0.12],
      [0, -0.12],
    ],
    thickness: 0.05,
  },
  pipe: { tubes: [[0, 0]], thickness: 0.05 },
}

function square(half: number): [number, number][] {
  return [
    [-half, -half],
    [half, -half],
    [half, half],
    [-half, half],
  ]
}

/** How far it is from one brace of a truss to the next, in metres. */
const BRACE = 0.5
const BRACE_THICKNESS = 0.02
/** Longer ones get fewer braces for their length. */
const MAX_BRACES = 100
const FLOOR_THICKNESS = 0.01
const SCREEN_THICKNESS = 0.08
/** How long the pieces of trusses are that are in the way of light. */
const PIECE = 1.5
/** What is lower than this has nothing below it to see. */
const LOW = 0.02

const up = new Vector3(0, 1, 0)

/** What is on the stage besides fixtures. */
export class Elements {
  readonly group = new Group()
  /** What is in the way of light, besides models. */
  #boxes: Matrix4[] = []
  #disposables: { dispose: () => void }[] = []
  /** Where models are, by their file. */
  #places: [file: string, place: Group][] = []
  /** Models that have been asked for, by their number. */
  readonly #models = new Map<number, { model?: Model }>()
  #wanted: readonly StageModel[] = []
  #plan = false
  readonly #onChange: () => void

  /** Calls back if a model appears later on. */
  constructor(onChange: () => void) {
    this.#onChange = onChange
  }

  set(elements: readonly StageElement[]) {
    this.#clear()
    const tubes: Matrix4[] = []
    for (const element of elements) {
      if (element.type === 'truss') {
        const { along, braces, pieces } = trussTubes(element)
        tubes.push(...along, ...braces)
        this.#boxes.push(...pieces)
      } else if (element.type === 'model') this.#addModel(element)
      else this.#add(element)
    }
    this.#fill()
    if (tubes.length === 0) return
    const geometry = this.#keep(new CylinderGeometry(0.5, 0.5, 1, 8, 1, true))
    const material = this.#keep(new MeshLambertMaterial({ color: 0x8b94a7 }))
    const mesh = this.#keep(new InstancedMesh(geometry, material, tubes.length))
    tubes.forEach((matrix, i) => mesh.setMatrixAt(i, matrix))
    mesh.frustumCulled = false
    this.group.add(mesh)
  }

  /** Makes a box larger so that everything is in it. */
  expand(bounds: Box3) {
    this.group.updateMatrixWorld(true)
    for (const child of this.group.children) bounds.expandByObject(child)
  }

  /** Adds what is in the way of light. */
  block(blockers: Blockers) {
    this.group.updateMatrixWorld(true)
    blockers.boxes.push(...this.#boxes)
    for (const [file, place] of this.#places) {
      const model = this.#modelOf(file)
      if (!model) continue
      const { corners, slack } = model.outline
      blockers.models.push({ corners, slack, matrix: place.matrixWorld })
    }
  }

  /** Whether they are seen from above. Models are translucent then, as they can have a roof. */
  setPlan(plan: boolean) {
    if (plan === this.#plan) return
    this.#plan = plan
    this.#fill()
  }

  /** Says which models there are. They are asked for if they are not known. */
  setModels(models: readonly StageModel[]) {
    this.#wanted = models
    const numbers = new Set(models.map(({ number }) => number))
    for (const [number, { model }] of this.#models) {
      if (numbers.has(number)) continue
      this.#models.delete(number)
      if (model) disposeModel(model)
    }
    for (const number of numbers) {
      if (number !== null && !this.#models.has(number)) this.#fetch(number)
    }
    this.#fill()
  }

  dispose() {
    this.#clear()
    this.setModels([])
  }

  #fetch(number: number) {
    const entry: { model?: Model } = {}
    this.#models.set(number, entry)
    fetchModel(number).then(
      (model) => {
        // It may not be needed any more.
        if (this.#models.get(number) !== entry) return disposeModel(model)
        entry.model = model
        this.#fill()
        this.#onChange()
      },
      (error: unknown) => console.error('Could not get a model:', error),
    )
  }

  #addModel({ file, position, rotation: turned, scale, up }: StageElement & { type: 'model' }) {
    const place = new Group()
    place.position.set(...position)
    place.quaternion.copy(rotation(turned))
    if (up === 'z') {
      place.quaternion.multiply(
        new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), -Math.PI / 2),
      )
    }
    place.scale.setScalar(scale)
    this.#places.push([file, place])
    this.group.add(place)
  }

  /** Puts models where they belong, if they are there. */
  #fill() {
    for (const [file, place] of this.#places) {
      place.clear()
      const model = this.#modelOf(file)
      if (!model) continue
      showThrough(model, this.#plan)
      place.add(new Mesh(model.geometry, model.materials))
    }
  }

  /** If it is there. */
  #modelOf(file: string): Model | undefined {
    const number = this.#wanted.find((model) => model.file === file)?.number
    return this.#models.get(number ?? -1)?.model
  }

  #clear() {
    this.#places = []
    this.#boxes = []
    this.group.clear()
    for (const disposable of this.#disposables.splice(0)) disposable.dispose()
  }

  #add(element: Exclude<StageElement, { type: 'truss' | 'model' }>) {
    const { type, position, size } = element
    const [width, second, third] = size
    const place = new Group()
    place.position.set(...position)
    if (type !== 'floor') place.quaternion.copy(rotation(element.rotation))
    const add = (color: number, [w, h, d]: Vector, at: Vector) => {
      const geometry: BufferGeometry = this.#keep(new BoxGeometry(w, h, d))
      const material: Material = this.#keep(new MeshLambertMaterial({ color }))
      const mesh = new Mesh(geometry, material)
      const edges = new LineSegments(
        this.#keep(new EdgesGeometry(geometry)),
        // Light does not fall on lines.
        this.#keep(new LineBasicMaterial({ color: 0x566079, depthWrite: false })),
      )
      mesh.position.set(...at)
      edges.position.set(...at)
      place.add(mesh, edges)
      const top = position[1] + at[1] + h / 2
      if (type === 'floor' && top < LOW) return
      const box = new Matrix4().makeTranslation(...at).scale(new Vector3(w, h, d))
      place.updateMatrix()
      this.#boxes.push(box.premultiply(place.matrix))
    }
    if (type === 'floor') {
      const at: Vector = [0, -FLOOR_THICKNESS / 2, -second / 2]
      add(0x262b36, [width, FLOOR_THICKNESS, second], at)
    } else if (type === 'screen') {
      add(0x0d1017, [width, second, SCREEN_THICKNESS], [0, 0, 0])
    } else {
      const height = second
      add(type === 'deck' ? 0x2f3542 : 0x3d4555, [width, height, third ?? 1], [0, height / 2, 0])
    }
    this.group.add(place)
  }

  #keep<T extends { dispose: () => void }>(disposable: T): T {
    this.#disposables.push(disposable)
    return disposable
  }
}

/** Where the tubes of a truss are: those along it, also in pieces, and between these. */
function trussTubes(truss: Extract<StageElement, { type: 'truss' }>) {
  const from = new Vector3(...truss.from)
  const to = new Vector3(...truss.to)
  const { tubes, thickness } = profiles[truss.profile]
  const along = to.clone().sub(from)
  const length = along.length()
  along.normalize()
  const isUpright = Math.abs(along.y) > 0.95
  const side = along
    .clone()
    .cross(isUpright ? new Vector3(0, 0, -1) : up)
    .normalize()
  const above = side.clone().cross(along)
  const point = ([x, y]: [number, number], distance: number) =>
    from.clone().addScaledVector(side, x).addScaledVector(above, y).addScaledVector(along, distance)

  const lengthwise = (tube: [number, number], start: number, end: number) =>
    between(point(tube, start * length), point(tube, end * length), thickness)
  const count = Math.min(Math.max(Math.round(length / PIECE), 1), MAX_BRACES)
  const pieces = tubes.flatMap((tube) =>
    Array.from({ length: count }, (_, i) => lengthwise(tube, i / count, (i + 1) / count)),
  )

  const result: Matrix4[] = []
  const braces = Math.min(Math.max(Math.round(length / BRACE), 1), MAX_BRACES)
  const sides = tubes.length === 2 ? 1 : tubes.length === 1 ? 0 : tubes.length
  for (let i = 0; i < sides; i++) {
    const pair = [tubes[i], tubes[(i + 1) % tubes.length]] as [[number, number], [number, number]]
    for (let brace = 0; brace < braces; brace++) {
      const [a, b] = brace % 2 === 0 ? pair : [pair[1], pair[0]]
      const start = point(a, (brace / braces) * length)
      const end = point(b, ((brace + 1) / braces) * length)
      result.push(between(start, end, BRACE_THICKNESS))
    }
  }
  return { along: tubes.map((tube) => lengthwise(tube, 0, 1)), braces: result, pieces }
}

/** Has a can reach from a point to another. */
function between(from: Vector3, to: Vector3, thickness: number): Matrix4 {
  const along = to.clone().sub(from)
  const length = along.length()
  const turned = new Quaternion().setFromUnitVectors(up, along.normalize())
  const middle = from.clone().add(to).multiplyScalar(0.5)
  return new Matrix4().compose(middle, turned, new Vector3(thickness, length, thickness))
}
