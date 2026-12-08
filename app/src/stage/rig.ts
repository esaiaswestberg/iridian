import {
  BoxGeometry,
  Color,
  CylinderGeometry,
  Group,
  InstancedMesh,
  MathUtils,
  Matrix4,
  MeshBasicMaterial,
  MeshLambertMaterial,
  Quaternion,
  Sphere,
  Vector3,
} from 'three'
import type { Axis, SceneFixture } from '../core'
import { type Joint, type Lens, type Primitive, bodyOf, lensMatrix } from './bodies'
import { FLOATS, HEADER, type LightFrame, light } from './frame'
import { poseOf } from './pose'
import type { Blockers } from './shadows'

/** A light, and where it is now. */
export interface RigLight {
  fixture: SceneFixture
  lens: Lens
  /** Where its numbers are in a frame. */
  offset: number
  /** The middle of its lens, and which way it is turned. It shines down if it is not. */
  position: Vector3
  quaternion: Quaternion
}

/** A fixture, and where its joints are now. */
interface Placed {
  fixture: SceneFixture
  /** Where the numbers of its first light are in a frame. */
  offset: number
  joints: Record<Joint, Matrix4>
}

/** Something that is drawn. */
interface Piece {
  placed: Placed
  primitive: Primitive
  joint: Joint
  /** Where it is, before its joint turns. */
  matrix: Matrix4
  /** If it is the lens of one. */
  light?: RigLight
}

const bodyColor = new Color(0x66718a)
/** That of those that are selected. */
export const selectedColor = new Color(0xffa41b)
/** That of a lens that is dark. */
const lensColor = new Color(0x14171f)

const [matrix, turn, color, scale] = [new Matrix4(), new Matrix4(), new Color(), new Vector3()]

const everything = new Sphere(new Vector3(), Infinity)

/** The bodies of all fixtures. Pieces that look the same are drawn together. */
export class Rig {
  readonly group = new Group()
  /** In the order of frames. */
  lights: RigLight[] = []
  #placed: Placed[] = []
  #selected: ReadonlySet<string> = new Set()
  readonly #pieces = new Map<InstancedMesh, Piece[]>()

  setFixtures(fixtures: readonly SceneFixture[]) {
    this.dispose()
    const pieces: Piece[] = []
    for (const fixture of fixtures) {
      const { parts, lenses } = bodyOf(fixture)
      const joints = { base: new Matrix4(), yoke: new Matrix4(), head: new Matrix4() }
      const offset = HEADER + this.lights.length * FLOATS
      const placed: Placed = { fixture, offset, joints }
      this.#placed.push(placed)
      for (const part of parts) pieces.push({ placed, ...part })
      for (const lens of lenses) {
        const light: RigLight = {
          fixture,
          lens,
          offset: HEADER + this.lights.length * FLOATS,
          position: new Vector3(),
          quaternion: new Quaternion(),
        }
        this.lights.push(light)
        const { primitive, joint } = lens
        pieces.push({ placed, primitive, joint, matrix: lensMatrix(lens), light })
      }
    }
    for (const primitive of ['box', 'can'] as const) {
      const all = pieces.filter((piece) => piece.primitive === primitive)
      this.#draw(all.filter(({ light }) => !light))
      this.#draw(all.filter(({ light }) => light))
    }
    this.#place(undefined, true)
    this.#light(undefined)
    this.setSelected(this.#selected)
  }

  /** Has some fixtures stand out, by their ids. */
  setSelected(ids: ReadonlySet<string>) {
    this.#selected = ids
    for (const [mesh, pieces] of this.#pieces) {
      if (pieces[0]?.light) continue
      pieces.forEach(({ placed }, i) => {
        mesh.setColorAt(i, ids.has(placed.fixture.id) ? selectedColor : bodyColor)
      })
      if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true
    }
  }

  /** Shows what the lights are doing. */
  update(frame: LightFrame) {
    this.#place(frame, false)
    this.#light(frame)
  }

  /** Adds what is in the way of light. Heads are where they are before they turn, which is about the same. */
  block(blockers: Blockers) {
    for (const { fixture, joints } of this.#placed) {
      for (const part of bodyOf(fixture).parts) {
        blockers.boxes.push(new Matrix4().multiplyMatrices(joints.base, part.matrix))
      }
    }
  }

  /** The fixture that a piece is of. */
  fixtureOf(mesh: unknown, instance: number | undefined): SceneFixture | undefined {
    const pieces = this.#pieces.get(mesh as InstancedMesh)
    return pieces?.[instance ?? -1]?.placed.fixture
  }

  dispose() {
    for (const mesh of this.#pieces.keys()) {
      mesh.geometry.dispose()
      for (const material of [mesh.material].flat()) material.dispose()
      mesh.dispose()
    }
    this.group.clear()
    this.lights = []
    this.#placed = []
    this.#pieces.clear()
  }

  /** Makes a mesh of alike pieces. */
  #draw(pieces: Piece[]) {
    const [first] = pieces
    if (!first) return
    const geometry =
      first.primitive === 'box' ? new BoxGeometry(1, 1, 1) : new CylinderGeometry(0.5, 0.5, 1, 20)
    const material = first.light ? new MeshBasicMaterial() : new MeshLambertMaterial()
    const mesh = new InstancedMesh(geometry, material, pieces.length)
    pieces.forEach((_, i) => mesh.setColorAt(i, first.light ? lensColor : bodyColor))
    // That of its first instance would not do.
    mesh.frustumCulled = false
    // Finding out the right one takes a while, and three.js would do so for each frame.
    mesh.boundingSphere = everything
    this.#pieces.set(mesh, pieces)
    this.group.add(mesh)
  }

  /** Turns the heads, and those that do not turn if `all`. */
  #place(frame: LightFrame | undefined, all: boolean) {
    const turns = ({ fixture }: Placed) => fixture.pan !== null || fixture.tilt !== null
    for (const placed of this.#placed) {
      if (!all && !turns(placed)) continue
      const { fixture, joints, offset } = placed
      if (all) {
        const { position, quaternion } = poseOf(fixture)
        joints.base.compose(position, quaternion, scale.set(1, 1, 1))
      }
      const angle = (of: number) => frame?.[offset + of] ?? 0
      joints.yoke.multiplyMatrices(joints.base, turned(fixture.pan, angle(light.pan)))
      joints.head.multiplyMatrices(joints.yoke, turned(fixture.tilt, angle(light.tilt)))
    }
    for (const [mesh, pieces] of this.#pieces) {
      pieces.forEach((piece, i) => {
        if (!all && (piece.joint === 'base' || !turns(piece.placed))) return
        const joint = piece.placed.joints[piece.joint]
        mesh.setMatrixAt(i, matrix.multiplyMatrices(joint, piece.matrix))
        mesh.instanceMatrix.needsUpdate = true
        if (!piece.light) return
        joint.decompose(piece.light.position, piece.light.quaternion, scale)
        piece.light.position.copy(piece.light.lens.position).applyMatrix4(joint)
      })
    }
  }

  /** Has the lenses glow. */
  #light(frame: LightFrame | undefined) {
    for (const [mesh, pieces] of this.#pieces) {
      pieces.forEach((piece, i) => {
        if (!piece.light) return
        mesh.setColorAt(i, glow(color, frame, piece.light.offset).add(lensColor))
      })
      if (mesh.instanceColor && pieces[0]?.light) mesh.instanceColor.needsUpdate = true
    }
  }
}

/** The colour of a light, and how bright it is. */
export function glow(to: Color, frame: LightFrame | undefined, offset: number): Color {
  const of = (number: number) => frame?.[offset + number] ?? 0
  return to
    .setRGB(of(light.red), of(light.green), of(light.blue))
    .multiplyScalar(of(light.intensity))
}

function turned(axis: Axis | null, degrees: number): Matrix4 {
  if (!axis) return turn.identity()
  const [x, y, z] = axis.direction
  return turn.makeRotationAxis(new Vector3(x, y, z), MathUtils.degToRad(degrees))
}
