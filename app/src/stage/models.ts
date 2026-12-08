import { invoke } from '@tauri-apps/api/core'
import { BufferAttribute, BufferGeometry, Color, DoubleSide, MeshLambertMaterial } from 'three'

/** Something to see. */
export interface Model {
  geometry: BufferGeometry
  /** One for each group of the geometry. */
  materials: MeshLambertMaterial[]
}

/** How many numbers there are for a part of a model: how many indices it has, and its colour. */
const PART = 5
/** How much of one there is to see if it is translucent. */
const TRANSLUCENT = 0.3

/** Asks for a model by its number. */
export async function fetchModel(number: number): Promise<Model> {
  return unpack(await invoke<ArrayBuffer>('model', { number }))
}

/** Makes sense of what the core sends. See src-tauri/src/models.rs. */
function unpack(buffer: ArrayBuffer): Model {
  const [corners = 0, count = 0, parts = 0] = new Uint32Array(buffer, 0, 3)
  const start = 3 + parts * PART
  const geometry = new BufferGeometry()
  const positions = new Float32Array(buffer, start * 4, corners * 3)
  geometry.setAttribute('position', new BufferAttribute(positions, 3))
  const indices = new Uint32Array(buffer, (start + corners * 3) * 4, count)
  geometry.setIndex(new BufferAttribute(indices, 1))
  const materials: MeshLambertMaterial[] = []
  let first = 0
  for (let i = 0; i < parts; i++) {
    const at = (3 + i * PART) * 4
    const [length = 0] = new Uint32Array(buffer, at, 1)
    const [red = 0, green = 0, blue = 0, opacity = 1] = new Float32Array(buffer, at + 4, 4)
    geometry.addGroup(first, length, i)
    first += length
    materials.push(
      new MeshLambertMaterial({
        color: new Color(red, green, blue),
        userData: { opacity },
        // They need no normals, and some have faces that are turned around.
        flatShading: true,
        side: DoubleSide,
      }),
    )
  }
  geometry.computeBoundingSphere()
  const model = { geometry, materials }
  showThrough(model, false)
  return model
}

/** Makes it translucent, or as it is meant to be. */
export function showThrough({ materials }: Model, translucent: boolean) {
  for (const material of materials) {
    const opacity = (material.userData as { opacity: number }).opacity
    material.opacity = translucent ? opacity * TRANSLUCENT : opacity
    material.transparent = material.opacity < 1
    material.depthWrite = !material.transparent
    material.needsUpdate = true
  }
}

export function disposeModel({ geometry, materials }: Model) {
  geometry.dispose()
  for (const material of materials) material.dispose()
}
