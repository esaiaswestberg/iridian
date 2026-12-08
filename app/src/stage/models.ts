import { invoke } from '@tauri-apps/api/core'
import {
  BufferAttribute,
  BufferGeometry,
  Color,
  DataTexture,
  DoubleSide,
  LinearFilter,
  LinearMipmapLinearFilter,
  MeshLambertMaterial,
  RepeatWrapping,
  SRGBColorSpace,
  Vector3,
} from 'three'
import type { StageModel } from '../core'

/** What a part of a fixture turns along with. */
export const joints = ['base', 'yoke', 'head'] as const

export type Joint = (typeof joints)[number]

/** Something to see. */
export interface Model {
  geometry: BufferGeometry
  /** One for each group of the geometry. */
  materials: MeshLambertMaterial[]
  textures: DataTexture[]
  /** The corners of triangles that cast shadows, and how far from the others they can be. */
  outline: { corners: Float32Array; slack: number }
  /** What each group turns along with, if it is that of a fixture. */
  joints: Joint[]
  /** Where light comes out, if it is. */
  lens: { joint: Joint; position: Vector3; width: number } | undefined
  /** Frees what was made of it. */
  onDispose?: () => void
}

/** How many numbers there are before all else. */
const HEADER = 11
/** Of each part of a model: how many indices it has, its colour, its image, where that has holes, and its joint. */
const PART = 8
/** Of each image. */
const IMAGE = 2
/** How much of one there is to see if it is translucent. */
const TRANSLUCENT = 0.3

/** Asks for a model by its number. */
async function fetchModel(number: number): Promise<Model> {
  return unpack(await invoke<ArrayBuffer>('model', { number }))
}

/** Gets models, and keeps them for as long as they are needed. */
export class Models {
  /** By their number. Those without a model have been asked for. */
  readonly #models = new Map<number, { model?: Model }>()
  #wanted: readonly StageModel[] = []
  readonly #onChange: () => void

  /** Calls back if a model appears later on. */
  constructor(onChange: () => void) {
    this.#onChange = onChange
  }

  /** Says which models there are. They are asked for if they are not known. */
  set(models: readonly StageModel[]) {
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
  }

  /** The one of a file, if it is there. */
  get(file: string, fixture: boolean): Model | undefined {
    const wanted = this.#wanted.find((model) => model.file === file && model.fixture === fixture)
    return this.#models.get(wanted?.number ?? -1)?.model
  }

  #fetch(number: number) {
    const entry: { model?: Model } = {}
    this.#models.set(number, entry)
    fetchModel(number).then(
      (model) => {
        // It may not be needed any more.
        if (this.#models.get(number) !== entry) return disposeModel(model)
        entry.model = model
        this.#onChange()
      },
      (error: unknown) => console.error('Could not get a model:', error),
    )
  }
}

/** Makes sense of what the core sends. See src-tauri/src/models.rs. */
function unpack(buffer: ArrayBuffer): Model {
  const header = new Uint32Array(buffer, 0, HEADER)
  const [corners = 0, count = 0, parts = 0, images = 0, outlined = 0] = header
  const [slack = 0] = new Float32Array(buffer, 20, 1)
  const lensJoint = joints[new Int32Array(buffer, 24, 1)[0] ?? -1]
  const [x, y, z, width = 0] = new Float32Array(buffer, 28, 4)
  // Where the next numbers are.
  let at = HEADER + parts * PART + images * IMAGE
  const next = (length: number) => {
    at += length
    return (at - length) * 4
  }
  const geometry = new BufferGeometry()
  const positions = new Float32Array(buffer, next(corners * 3), corners * 3)
  geometry.setAttribute('position', new BufferAttribute(positions, 3))
  if (images > 0) {
    const uvs = new Float32Array(buffer, next(corners * 2), corners * 2)
    geometry.setAttribute('uv', new BufferAttribute(uvs, 2))
  }
  const indices = new Uint32Array(buffer, next(count), count)
  geometry.setIndex(new BufferAttribute(indices, 1))
  const outline = new Float32Array(outlined * 3)
  new Uint32Array(buffer, next(outlined), outlined).forEach((corner, i) => {
    outline.set(positions.subarray(corner * 3, corner * 3 + 3), i * 3)
  })
  const textures: DataTexture[] = []
  for (let i = 0; i < images; i++) {
    const size = new Uint32Array(buffer, (HEADER + parts * PART + i * IMAGE) * 4, IMAGE)
    const [width = 0, height = 0] = size
    const pixels = new Uint8Array(buffer, next(width * height), width * height * 4)
    textures.push(texture(pixels, width, height))
  }
  const materials: MeshLambertMaterial[] = []
  const turns: Joint[] = []
  let first = 0
  for (let i = 0; i < parts; i++) {
    const part = (HEADER + i * PART) * 4
    const [length = 0] = new Uint32Array(buffer, part, 1)
    const [red = 0, green = 0, blue = 0, opacity = 1] = new Float32Array(buffer, part + 4, 4)
    const [image = -1] = new Int32Array(buffer, part + 20, 1)
    const [cutoff = 0] = new Float32Array(buffer, part + 24, 1)
    turns.push(joints[new Uint32Array(buffer, part + 28, 1)[0] ?? 0] ?? 'base')
    geometry.addGroup(first, length, i)
    first += length
    const material = new MeshLambertMaterial({
      color: new Color(red, green, blue),
      userData: { opacity },
      // They need no normals, and some have faces that are turned around.
      flatShading: true,
      side: DoubleSide,
    })
    const map = textures[image]
    if (map) {
      material.map = map
      material.alphaTest = cutoff
      material.onBeforeCompile = tintLight
    }
    materials.push(material)
  }
  geometry.computeBoundingSphere()
  const model: Model = {
    geometry,
    materials,
    textures,
    outline: { corners: outline, slack },
    joints: turns,
    lens: lensJoint && { joint: lensJoint, position: new Vector3(x, y, z), width },
  }
  showThrough(model, false)
  return model
}

function texture(pixels: Uint8Array<ArrayBuffer>, width: number, height: number) {
  const texture = new DataTexture(pixels, width, height)
  texture.colorSpace = SRGBColorSpace
  texture.wrapS = texture.wrapT = RepeatWrapping
  texture.magFilter = LinearFilter
  texture.minFilter = LinearMipmapLinearFilter
  texture.generateMipmaps = true
  // Floors are seen from the side.
  texture.anisotropy = 8
  texture.needsUpdate = true
  return texture
}

/** Has the light of beams take on the colour of an image. `beams.ts` finds how bright that is in the alpha channel, which is 1 otherwise. */
function tintLight(shader: { fragmentShader: string }) {
  shader.fragmentShader = shader.fragmentShader.replace(
    '#include <dithering_fragment>',
    `#include <dithering_fragment>
#ifdef OPAQUE
  gl_FragColor.a = 0.5 * min(max(max(diffuseColor.r, diffuseColor.g), diffuseColor.b), 1.0);
#endif`,
  )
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

function disposeModel(model: Model) {
  const { geometry, materials, textures, onDispose } = model
  onDispose?.()
  geometry.dispose()
  for (const texture of textures) texture.dispose()
  for (const material of materials) material.dispose()
}
