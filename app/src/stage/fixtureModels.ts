import {
  Box3,
  BufferAttribute,
  BufferGeometry,
  Color,
  DoubleSide,
  MeshLambertMaterial,
  Vector3,
} from 'three'
import type { FixtureModel } from './bodies'
import { type Joint, type Model, joints } from './models'

/** Fixtures are mostly black, as is the view: this much light comes from even those, so that they can be seen. */
const DARKEST = 0.09

/** The model of fixtures, ready to be drawn many times. */
export interface ReadyModel extends FixtureModel {
  geometries: Partial<Record<Joint, BufferGeometry>>
}

const ready = new WeakMap<Model, ReadyModel>()

/** Splits a model into what turns together. Each part is drawn at once, whatever its colours. */
export function prepare(model: Model): ReadyModel {
  const known = ready.get(model)
  if (known) return known
  const { geometry, materials, lens } = model
  const corners = geometry.getAttribute('position')
  const index = geometry.getIndex()?.array ?? new Uint32Array()
  const colors = new Float32Array(corners.count * 3)
  const indices: Record<Joint, number[]> = { base: [], yoke: [], head: [] }
  const color = new Color()
  for (const { start, count, materialIndex = 0 } of geometry.groups) {
    const joint = model.joints[materialIndex] ?? 'base'
    color.copy(materials[materialIndex]?.color ?? color.set(1, 1, 1))
    for (const part of ['r', 'g', 'b'] as const) {
      color[part] = DARKEST + (1 - DARKEST) * color[part]
    }
    for (const corner of index.subarray(start, start + count)) {
      color.toArray(colors, corner * 3)
      indices[joint].push(corner)
    }
  }
  const made: ReadyModel = { bounds: {}, geometries: {}, lens }
  const colorOf = new BufferAttribute(colors, 3)
  const at = new Vector3()
  for (const joint of joints) {
    if (indices[joint].length === 0) continue
    const part = new BufferGeometry()
    part.setAttribute('position', corners)
    part.setAttribute('color', colorOf)
    part.setIndex(indices[joint])
    const box = new Box3()
    for (const corner of indices[joint]) box.expandByPoint(at.fromBufferAttribute(corners, corner))
    part.boundingBox = box
    made.geometries[joint] = part
    made.bounds[joint] = box
  }
  ready.set(model, made)
  model.onDispose = () => {
    for (const geometry of Object.values(made.geometries)) geometry.dispose()
  }
  return made
}

/** For models of which some are selected. Those have the colour of their instance, and others that of the model. */
export function modelMaterial() {
  // They need no normals, and some have faces that are turned around.
  const material = new MeshLambertMaterial({
    vertexColors: true,
    flatShading: true,
    side: DoubleSide,
  })
  material.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader.replace(
      '#include <color_vertex>',
      'vColor = vec4(instanceColor.r < 0.0 ? color : instanceColor.rgb, 1.0);',
    )
  }
  return material
}

/** Of instances that have the colours of the model. */
export const asModelled = new Color(-1, -1, -1)
