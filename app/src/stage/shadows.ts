import {
  BoxGeometry,
  BufferAttribute,
  Camera,
  DataTexture,
  DepthTexture,
  DoubleSide,
  DynamicDrawUsage,
  FloatType,
  GLSL3,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  LessEqualCompare,
  LinearFilter,
  type Matrix4,
  Mesh,
  NearestFilter,
  NoBlending,
  RGBAFormat,
  RedFormat,
  Scene,
  ShaderMaterial,
  Sphere,
  type Texture,
  Uniform,
  Vector3,
  WebGLRenderTarget,
  type WebGLRenderer,
} from 'three'
import type { Beam } from './beams'

/** What is in the way of light. */
export interface Blockers {
  /** Where boxes are that are a metre in size before that. */
  boxes: Matrix4[]
  /** The corners of their triangles, how far these can be from what is seen, and where the model is. */
  models: { corners: Float32Array; slack: number; matrix: Matrix4 }[]
}

/** How large the picture of all shadows is, in pixels. */
const SIZE = 2048
/** How many tiles there are in each direction: at first, and at most. */
const FEW = 16
const MANY = 64
/** What is closer to a light than this is not in its way, in metres. It can be in a truss, or belong to it. */
const NEAR = 0.5
/** How many triangles of models are drawn together. */
const TOGETHER = 32
/** How many triangles of models there can be in all. */
const MOST = 100_000
/** How wide textures are that are lists of matrices and corners. */
const WIDTH = 1024

/** GLSL for how deep in its tile something is, from -1 to 1. It is drawn as a camera would see it that is where the sides of the beam meet. */
export const depthInTile = /* glsl */ `
/** Multiplied by how wide the beam is there. */
float deep(float radius, float slope, float far, float along) {
  float start = radius + slope * ${NEAR.toFixed(1)};
  float end = radius + slope * far;
  return (start + end) * (along - ${NEAR.toFixed(1)}) / (far - ${NEAR.toFixed(1)}) - start;
}

float depthInTile(float radius, float slope, float far, float along) {
  return deep(radius, slope, far, along) / (radius + slope * along);
}
`

const vertexShader = /* glsl */ `
uniform highp sampler2D lights;
uniform highp sampler2D things;
uniform float grid;
in vec2 pair; // the tile of a light, and the number of a thing
out float gl_ClipDistance[4];

vec3 unrotate(vec4 q, vec3 v) {
  return v + 2.0 * cross(-q.xyz, cross(-q.xyz, v) + q.w * v);
}

vec4 number(int i) {
  return texelFetch(things, ivec2(i % ${WIDTH}, i / ${WIDTH}), 0);
}

${depthInTile}

void main() {
  int thing = int(pair.y);
#ifdef BOXES
  vec4 at = vec4(position, 1.0);
  vec3 world = vec3(dot(number(thing * 3), at), dot(number(thing * 3 + 1), at), dot(number(thing * 3 + 2), at));
#else
  vec3 world = number(thing * ${TOGETHER * 3} + gl_VertexID).xyz;
#endif
  int row = int(pair.x);
  vec4 origin = texelFetch(lights, ivec2(0, row), 0); // and the radius
  vec4 turn = texelFetch(lights, ivec2(1, row), 0);
  vec2 size = texelFetch(lights, ivec2(2, row), 0).xy; // the slope, and the length
  vec3 place = unrotate(turn, world - origin.xyz) * vec3(1.0, -1.0, 1.0);
  float radius = origin.w + size.x * place.y;
  gl_ClipDistance[0] = radius - place.x;
  gl_ClipDistance[1] = radius + place.x;
  gl_ClipDistance[2] = radius - place.z;
  gl_ClipDistance[3] = radius + place.z;
  vec2 tile = vec2(mod(pair.x, grid), floor(pair.x / grid));
  vec2 middle = (tile + 0.5) / grid * 2.0 - 1.0;
  gl_Position = vec4(
    place.xz / grid + middle * radius, deep(origin.w, size.x, size.y, place.y), radius
  );
}
`

const fragmentShader = /* glsl */ `
out vec4 color;
void main() {
  color = vec4(1.0);
}
`

/** Finds out what is in the way of beams. Each has a small picture, a tile, of how far it gets. All of them are drawn at once. */
export class Shadows {
  readonly #renderer: WebGLRenderer
  readonly #target = new WebGLRenderTarget(SIZE, SIZE, { format: RedFormat })
  readonly #scene = new Scene()
  readonly #camera = new Camera()
  /** Where the beams are. The GPU may still need the last one, and writing to that would take until it is done. */
  readonly #lights = [1, 2, 3].map(() => list(3, MANY * MANY))
  readonly #current: Uniform<DataTexture>
  readonly #grid = new Uniform(FEW)
  readonly #boxes: Drawn
  readonly #triangles: Drawn
  #tree = new Tree([])
  /** How far from what is seen blockers can be. */
  slack = 0

  constructor(renderer: WebGLRenderer) {
    this.#renderer = renderer
    const depths = new DepthTexture(SIZE, SIZE, FloatType)
    depths.compareFunction = LessEqualCompare
    depths.magFilter = depths.minFilter = LinearFilter
    this.#target.depthTexture = depths
    this.#current = new Uniform(this.#nextLights())
    const uniforms = { lights: this.#current, grid: this.#grid }
    const box = new BoxGeometry()
    this.#boxes = new Drawn(box, uniforms, true)
    const together = new BoxGeometry()
    together.setIndex(null)
    together.setAttribute('position', new BufferAttribute(new Float32Array(TOGETHER * 9), 3))
    this.#triangles = new Drawn(together, uniforms, false)
    this.#scene.add(this.#boxes.mesh, this.#triangles.mesh)
  }

  dispose() {
    this.#target.depthTexture?.dispose()
    this.#target.dispose()
    for (const texture of this.#lights) texture.dispose()
    this.#boxes.dispose()
    this.#triangles.dispose()
  }

  get texture(): Texture | null {
    return this.#target.depthTexture
  }

  get grid() {
    return this.#grid.value
  }

  setBlockers({ boxes, models }: Blockers) {
    this.#grid.value = FEW
    this.slack = 0
    const things: Thing[] = []
    const numbers = new Float32Array(boxes.length * 12)
    boxes.forEach((matrix, i) => {
      // Without the last row, which is always the same.
      const rows = matrix.clone().transpose().elements
      numbers.set(rows.slice(0, 12), i * 12)
      const { elements: e } = matrix
      // Half of its diagonal.
      const radius = Math.hypot(...[0, 1, 2, 4, 5, 6, 8, 9, 10].map((j) => e[j] ?? 0)) / 2
      const sphere = new Sphere(new Vector3().setFromMatrixPosition(matrix), radius)
      things.push({ sphere, drawn: this.#boxes, number: i })
    })
    this.#boxes.setThings(numbers)

    const groups: Float32Array[] = []
    let triangles = 0
    const point = new Vector3()
    for (const { corners, slack, matrix } of models) {
      triangles += corners.length / 9
      if (triangles > MOST) break
      this.slack = Math.max(this.slack, slack * matrix.getMaxScaleOnAxis())
      for (let start = 0; start < corners.length; start += TOGETHER * 9) {
        // The rest are all in the same place, and cannot be seen.
        const group = new Float32Array(TOGETHER * 12)
        const points: Vector3[] = []
        for (let i = 0; i < TOGETHER * 3; i++) {
          if (start + i * 3 >= corners.length) break
          point.fromArray(corners, start + i * 3).applyMatrix4(matrix)
          points.push(point.clone())
          point.toArray(group, i * 4)
        }
        const sphere = new Sphere().setFromPoints(points)
        things.push({ sphere, drawn: this.#triangles, number: groups.length })
        groups.push(group)
      }
    }
    const all = new Float32Array(groups.length * TOGETHER * 12)
    groups.forEach((group, i) => all.set(group, i * group.length))
    this.#triangles.setThings(all)
    this.#tree = new Tree(things)
  }

  #nextLights() {
    const [next] = this.#lights.splice(0, 1) as [DataTexture]
    this.#lights.push(next)
    return next
  }

  /** Gives tiles to beams that could have something in their way, and draws these. */
  draw(beams: readonly Beam[]) {
    const renderer = this.#renderer
    // Even if there are no shadows, as beams cannot be drawn without the texture.
    renderer.initRenderTarget(this.#target)
    if (!renderer.extensions.has('WEBGL_clip_cull_distance')) return
    const lights = this.#nextLights()
    const numbers = lights.image.data as Float32Array
    let tiles = 0
    for (const beam of beams) {
      if (tiles >= MANY * MANY || beam.length < NEAR * 2) continue
      let isBlocked = false
      this.#tree.find(beam, ({ drawn, number }) => {
        isBlocked = true
        drawn.add(tiles, number)
      })
      if (!isBlocked) continue
      beam.tile = tiles
      const { position, quaternion, radius, slope, length } = beam
      const row = [...position, radius, ...quaternion, slope, length, 0, 0]
      numbers.set(row, tiles * 12)
      tiles++
    }
    this.#boxes.finish()
    this.#triangles.finish()
    if (tiles === 0) return
    // They do not get larger again, as that could be seen.
    while (tiles > this.#grid.value ** 2) this.#grid.value *= 2
    lights.needsUpdate = true
    this.#current.value = lights

    const gl = renderer.getContext()
    const CLIP_DISTANCE0 = 0x3000
    for (let i = 0; i < 4; i++) gl.enable(CLIP_DISTANCE0 + i)
    renderer.setRenderTarget(this.#target)
    renderer.render(this.#scene, this.#camera)
    renderer.setRenderTarget(null)
    for (let i = 0; i < 4; i++) gl.disable(CLIP_DISTANCE0 + i)
  }
}

/** A texture with numbers. */
function list(width: number, height: number) {
  const data = new Float32Array(width * height * 4)
  const texture = new DataTexture(data, width, height, RGBAFormat, FloatType)
  texture.minFilter = texture.magFilter = NearestFilter
  texture.needsUpdate = true
  return texture
}

/** Things of a kind, which are drawn for each light that they are in the way of. */
class Drawn {
  readonly mesh: Mesh<InstancedBufferGeometry, ShaderMaterial>
  readonly #things: Uniform<DataTexture>
  #pairs = new Float32Array(256 * 2)
  #count = 0

  constructor(shape: BoxGeometry, uniforms: Record<string, Uniform>, isBoxes: boolean) {
    this.#things = new Uniform(list(WIDTH, 1))
    const geometry = new InstancedBufferGeometry()
    geometry.setIndex(shape.index)
    geometry.setAttribute('position', shape.getAttribute('position'))
    const material = new ShaderMaterial({
      glslVersion: GLSL3,
      defines: isBoxes ? { BOXES: 1 } : {},
      uniforms: { ...uniforms, things: this.#things },
      vertexShader,
      fragmentShader,
      extensions: { clipCullDistance: true, multiDraw: false },
      // Models can have faces that are turned around.
      side: DoubleSide,
      blending: NoBlending,
      colorWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: 2,
      polygonOffsetUnits: 2,
    })
    this.mesh = new Mesh(geometry, material)
    this.mesh.frustumCulled = false
    this.#grow()
  }

  setThings(numbers: Float32Array) {
    this.#things.value.dispose()
    this.#things.value = list(WIDTH, Math.max(Math.ceil(numbers.length / 4 / WIDTH), 1))
    ;(this.#things.value.image.data as Float32Array).set(numbers)
  }

  add(tile: number, thing: number) {
    if (this.#count * 2 === this.#pairs.length) {
      const before = this.#pairs
      this.#pairs = new Float32Array(before.length * 2)
      this.#pairs.set(before)
      this.#grow()
    }
    this.#pairs[this.#count * 2] = tile
    this.#pairs[this.#count * 2 + 1] = thing
    this.#count++
  }

  /** That was all for this time. */
  finish() {
    const pair = this.mesh.geometry.getAttribute('pair') as InstancedBufferAttribute
    this.mesh.visible = this.#count > 0
    this.mesh.geometry.instanceCount = this.#count
    pair.clearUpdateRanges()
    pair.addUpdateRange(0, this.#count * 2)
    pair.needsUpdate = true
    this.#count = 0
  }

  dispose() {
    this.#things.value.dispose()
    this.mesh.geometry.dispose()
    this.mesh.material.dispose()
  }

  #grow() {
    // So that what was on the GPU is freed.
    this.mesh.geometry.dispose()
    const pair = new InstancedBufferAttribute(this.#pairs, 2)
    pair.setUsage(DynamicDrawUsage)
    this.mesh.geometry.setAttribute('pair', pair)
  }
}

interface Thing {
  /** It is somewhere in there. */
  sphere: Sphere
  drawn: Drawn
  number: number
}

/** Finds things quickly. Those that are near each other are in a sphere, along with others in a larger one, and so on. */
class Tree {
  readonly #things: Thing[]
  /** The middle and radius of each sphere. Those within the one at i are at 2i + 1 and 2i + 2. */
  readonly #spheres: Float32Array

  constructor(things: Thing[]) {
    this.#things = things
    this.#spheres = new Float32Array(4 * (4 * things.length + 1))
    if (things.length > 0) this.#build(0, 0, things.length)
  }

  #build(at: number, from: number, to: number): Sphere {
    const [first] = this.#things.slice(from, from + 1)
    if (!first) return new Sphere()
    let sphere = first.sphere
    if (to - from > 1) {
      // Half of them, along where they are furthest apart.
      const things = this.#things.slice(from, to)
      const least = new Vector3(Infinity, Infinity, Infinity)
      const most = new Vector3(-Infinity, -Infinity, -Infinity)
      for (const { sphere } of things) {
        least.min(sphere.center)
        most.max(sphere.center)
      }
      const { x, y, z } = most.sub(least)
      const axis = x >= y && x >= z ? 'x' : y >= z ? 'y' : 'z'
      things.sort((a, b) => a.sphere.center[axis] - b.sphere.center[axis])
      things.forEach((thing, i) => (this.#things[from + i] = thing))
      const middle = (from + to) >> 1
      sphere = this.#build(at * 2 + 1, from, middle).clone()
      sphere.union(this.#build(at * 2 + 2, middle, to))
    }
    this.#spheres.set([...sphere.center, sphere.radius], at * 4)
    return sphere
  }

  /** Calls back with what could be in a beam. */
  find(beam: Beam, found: (thing: Thing) => void) {
    direction.set(0, -1, 0).applyQuaternion(beam.quaternion)
    if (this.#things.length > 0) this.#find(0, 0, this.#things.length, beam, found)
  }

  #find(at: number, from: number, to: number, beam: Beam, found: (thing: Thing) => void) {
    const spheres = this.#spheres
    const { position, slope, length } = beam
    const x = (spheres[at * 4] ?? 0) - position.x
    const y = (spheres[at * 4 + 1] ?? 0) - position.y
    const z = (spheres[at * 4 + 2] ?? 0) - position.z
    const radius = spheres[at * 4 + 3] ?? 0
    const along = x * direction.x + y * direction.y + z * direction.z
    if (along < NEAR - radius || along > length + radius) return
    const aside = Math.sqrt(Math.max(x * x + y * y + z * z - along * along, 0))
    // The sides of the beam are slanted, so the closest point is further along.
    if (aside > beam.radius + slope * Math.max(along, 0) + radius * Math.sqrt(1 + slope * slope))
      return
    const thing = this.#things[from]
    if (to - from === 1) {
      if (thing) found(thing)
      return
    }
    const middle = (from + to) >> 1
    this.#find(at * 2 + 1, from, middle, beam, found)
    this.#find(at * 2 + 2, middle, to, beam, found)
  }
}

const direction = new Vector3()
