import { goboTexture } from './gobos'
import { type Shadows, depthInTile } from './shadows'
import {
  AddEquation,
  BackSide,
  type Camera,
  CustomBlending,
  DynamicDrawUsage,
  GLSL3,
  Group,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  Float32BufferAttribute,
  type Matrix4,
  Mesh,
  OneFactor,
  type Quaternion,
  ShaderMaterial,
  type Texture,
  Uniform,
  Vector2,
  type Vector3,
} from 'three'

/** A cone of light. */
export interface Beam {
  /** The middle of where it starts. */
  position: Vector3
  /** It points down if it is not turned. */
  quaternion: Quaternion
  /** At the start, in metres. */
  radius: number
  /** How much the radius grows with each metre. */
  slope: number
  /** In metres. */
  length: number
  /** How much light there is. */
  color: { r: number; g: number; b: number }
  /** What `goboLayer` says. */
  gobo: number
  /** Where its shadows are, or -1 if it has none. See shadows.ts. */
  tile: number
}

/** Numbers of each beam, by attribute. */
const SIZE = 4
/** Beams are drawn with less detail if they are smaller than this, in pixels. */
const SMALL = 60

const vertexShader = /* glsl */ `
// On a circle, and how far along the beam.
in vec4 origin; // and the radius
in vec4 turn;
in vec4 tint; // and the slope
in vec4 extent; // the length, the gobo, and the tile of shadows
flat out vec4 vOrigin;
flat out vec4 vTurn;
flat out vec4 vTint;
flat out vec3 vExtent;

vec3 rotate(vec4 q, vec3 v) {
  return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

void main() {
  vOrigin = origin;
  vTurn = turn;
  vTint = tint;
  vExtent = extent.xyz;
  float along = position.z * extent.x;
  vec2 across = position.xy * (origin.w + tint.w * along) * HULL;
  vec3 world = origin.xyz + rotate(turn, vec3(across.x, -along, across.y));
  gl_Position = projectionMatrix * viewMatrix * vec4(world, 1.0);
}
`

const fragmentShader = /* glsl */ `
uniform sampler2D depths;
uniform sampler2D things;
uniform mat4 unproject;
uniform vec2 resolution;
uniform float haze;
uniform mediump sampler2DArray gobos;
uniform highp sampler2DShadow shadows;
uniform float grid;
uniform float slack;
flat in vec4 vOrigin;
flat in vec4 vTurn;
flat in vec4 vTint;
flat in vec3 vExtent;
out vec4 color;

vec3 unrotate(vec4 q, vec3 v) {
  return v + 2.0 * cross(-q.xyz, cross(-q.xyz, v) + q.w * v);
}

vec3 at(vec2 uv, float depth) {
  vec4 world = unproject * vec4(vec3(uv, depth) * 2.0 - 1.0, 1.0);
  return world.xyz / world.w;
}

/** Where a point is in the beam: sideways, along it, and sideways. */
vec3 inBeam(vec3 world) {
  return unrotate(vTurn, world - vOrigin.xyz) * vec3(1.0, -1.0, 1.0);
}

/** How much light arrives where the beam is as wide as that. Wide beams are not quite as dim as in reality. */
float strength(float radius) {
  return 0.4 * pow(radius, -1.4);
}

/** How much of the light comes through the gobo. The place is from -1 to 1. */
float pattern(vec2 place, float level) {
  return vExtent.y > 0.0 ? textureLod(gobos, vec3(place * 0.5 + 0.5, vExtent.y - 1.0), level).r : 1.0;
}

/** Different for each pixel, from 0 to 1. */
float noise() {
  return fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
}

${depthInTile}

/** How much light gets there, from 0 to 1. */
float reaches(vec3 place) {
  if (vExtent.z < 0.0) return 1.0;
  float radius = vOrigin.w + vTint.w * place.y;
  // Things are not in the way of their own light, even if it is not known exactly where they are.
  float pixel = 2.0 * radius * grid / float(textureSize(shadows, 0).x);
  float before = place.y - 0.03 - pixel - slack;
  vec2 inTile = clamp(place.xz / radius * 0.5 + 0.5, 0.0, 1.0);
  vec2 tile = vec2(mod(vExtent.z, grid), floor(vExtent.z / grid));
  float depth = depthInTile(vOrigin.w, vTint.w, vExtent.x, before) * 0.5 + 0.5;
  return textureLod(shadows, vec3((tile + inTile) / grid, clamp(depth, 0.0, 1.0)), 0.0);
}

/** How much light arrives at what is behind the beam. The normal does not have to be one. */
float pool(vec3 place, vec3 normal, float footprint) {
  // Not on the light itself.
  if (place.y < 0.05 || place.y > vExtent.x) return 0.0;
  float radius = vOrigin.w + vTint.w * place.y;
  float edge = length(place.xz) / radius;
  if (edge >= 1.0) return 0.0;
  float facing = -dot(normalize(normal), normalize(place));
  // As large as a pixel on it is, as gobos are 128 pixels.
  float level = log2(max(footprint / radius * 64.0, 1.0));
  // With a gobo, the edge is sharp.
  float soft = smoothstep(1.0, vExtent.y > 0.0 ? 0.9 : 0.3, edge);
  return max(facing, 0.0) * soft * strength(radius) * pattern(place.xz / radius, level);
}

/** The colour of what is behind the beam, if that has an image on it. See models.ts. */
vec3 tint(vec2 uv) {
  vec4 thing = texture(things, uv);
  if (thing.a > 0.99) return vec3(1.0);
  float brightest = max(max(thing.r, thing.g), max(thing.b, 1e-4));
  return thing.rgb / brightest * min(thing.a * 2.0, 1.0);
}

void main() {
  // What is looked at through the beam, from the camera to the first thing behind it.
  // Exactly where the depth is known, as normals would be wrong otherwise.
  vec2 size = vec2(textureSize(depths, 0));
  vec2 uv = (floor(gl_FragCoord.xy / resolution * size) + 0.5) / size;
  vec3 start = inBeam(at(uv, 0.0));
  float depth = texture(depths, uv).r;
  vec3 end = inBeam(at(uv, depth));
  vec3 across = dFdx(end);
  vec3 up = dFdy(end);
  float far = distance(start, end);
  vec3 ray = (end - start) / far;

  // From where to where that is within the ends of the beam,
  float near = 0.0;
  if (abs(ray.y) > 1e-5) {
    float a = -start.y / ray.y;
    float b = (vExtent.x - start.y) / ray.y;
    near = max(near, min(a, b));
    far = min(far, max(a, b));
  } else if (start.y < 0.0 || start.y > vExtent.x) discard;

  // and within its sides.
  float slope = vTint.w;
  float radius = vOrigin.w + slope * start.y;
  float a = dot(ray.xz, ray.xz) - slope * slope * ray.y * ray.y;
  float b = dot(start.xz, ray.xz) - slope * ray.y * radius;
  float c = dot(start.xz, start.xz) - radius * radius;
  float inside = b * b - a * c;
  if (inside > 0.0) {
    float root = sqrt(inside);
    float first = (-b - root) / a;
    float second = (-b + root) / a;
    if (a > 0.0) {
      near = max(near, first);
      far = min(far, second);
    } else if (ray.y > 0.0) near = max(near, first);
    // It is along the beam, and the other cone is the mirror image behind the light.
    else far = min(far, second);
  } else if (a > 0.0) discard;
  if (far <= near) discard;

  vec3 onThings = vec3(0.0);
  if (depth < 1.0) {
    vec3 normal = cross(across, up);
    // It is towards the camera, as that can see it.
    normal *= sign(dot(normal, -ray));
    float footprint = max(length(across), length(up));
    float light = pool(end, normal, footprint);
    if (light > 0.0) onThings = light * reaches(end) * tint(uv);
  }

  float inAir = 0.0;
  if (vExtent.y > 0.0) {
    // Patterns are too fine for few places, so these are not the same for all pixels.
    float first = noise();
    for (int i = 0; i < STEPS; i++) {
      vec3 point = start + ray * mix(near, far, (float(i) + first) / float(STEPS));
      float radius = vOrigin.w + slope * point.y;
      inAir += strength(radius) * pattern(point.xz / radius, 1.5) * reaches(point) / float(STEPS);
    }
  } else {
    float done = 0.0;
    float first = vExtent.z < 0.0 ? 0.0 : noise() * 0.5;
    for (int i = 0; i < SAMPLES; i++) {
      vec3 point = start + ray * mix(near, far, places[i]);
      float radius = vOrigin.w + slope * point.y;
      float edge = max(0.0, 1.0 - dot(point.xz, point.xz) / (radius * radius));
      float light = weights[i] * edge * strength(radius);
      if (vExtent.z >= 0.0) {
        // Shadows are not as smooth as light, so it takes more places, which are not the same for all pixels.
        vec3 a = start + ray * mix(near, far, done + weights[i] * first);
        vec3 b = start + ray * mix(near, far, done + weights[i] * (first + 0.5));
        light *= 0.5 * (reaches(a) + reaches(b));
        done += weights[i];
      }
      inAir += light;
    }
  }
  color = vec4(vTint.rgb * (inAir * (far - near) * haze + onThings * 0.8), 1.0);
}
`

// Those of Gauss and Legendre, which need very few.
const samples = [
  { places: [0.5], weights: [1] },
  { places: [0.1127, 0.5, 0.8873], weights: [0.27778, 0.44444, 0.27778] },
]

/** Draws the beams of lights in the haze, and their light on things. It is to be drawn after everything else, on a picture of its own. */
export class Beams {
  readonly group = new Group()
  readonly #uniforms = {
    depths: new Uniform<Texture | null>(null),
    things: new Uniform<Texture | null>(null),
    unproject: new Uniform<Matrix4 | null>(null),
    resolution: new Uniform(new Vector2()),
    haze: new Uniform(0),
    gobos: new Uniform(goboTexture()),
    shadows: new Uniform<Texture | null>(null),
    grid: new Uniform(1),
    slack: new Uniform(0),
  }
  /** With little detail, and with more. */
  readonly #levels: [Level, Level]

  constructor() {
    const level = (segments: number, { places, weights }: (typeof samples)[number]) => {
      const list = (numbers: number[]) =>
        `float[](${numbers.map((number) => number.toFixed(5)).join(', ')})`
      const constants = `const float places[SAMPLES] = ${list(places)};
const float weights[SAMPLES] = ${list(weights)};`
      const material = new ShaderMaterial({
        glslVersion: GLSL3,
        uniforms: this.#uniforms,
        defines: {
          SAMPLES: places.length,
          STEPS: places.length * 4,
          HULL: (1 / Math.cos(Math.PI / segments)).toFixed(5),
        },
        vertexShader,
        fragmentShader: `${constants}\n${fragmentShader}`,
        // The far sides, so that they are seen from within, too. The shader looks at the depth.
        side: BackSide,
        depthTest: false,
        depthWrite: false,
        transparent: true,
        blending: CustomBlending,
        blendEquation: AddEquation,
        blendSrc: OneFactor,
        blendDst: OneFactor,
      })
      return new Level(segments, material)
    }
    const [few, more] = samples as [(typeof samples)[number], (typeof samples)[number]]
    this.#levels = [level(8, few), level(24, more)]
    for (const { mesh } of this.#levels) this.group.add(mesh)
  }

  dispose() {
    for (const level of this.#levels) level.dispose()
    this.#uniforms.gobos.value.dispose()
  }

  /** `height` is that of the picture, in pixels. */
  set(beams: readonly Beam[], camera: Camera, height: number) {
    const [small, large] = this.#levels
    const places = [0, 0] as [number, number]
    const scale = (camera.projectionMatrix.elements[5] * height) / 2
    const isPerspective = camera.projectionMatrix.elements[15] === 0
    for (const beam of beams) {
      const away = isPerspective
        ? Math.max(camera.position.distanceTo(beam.position) - beam.length, 0.1)
        : 1
      const size = ((beam.radius + beam.slope * beam.length) * scale) / away
      if (size < SMALL) small.set(places[0]++, beam)
      else large.set(places[1]++, beam)
    }
    small.finish(places[0])
    large.finish(places[1])
  }

  /** Says where the shadows are. */
  shade({ texture, grid, slack }: Shadows) {
    this.#uniforms.shadows.value = texture
    this.#uniforms.grid.value = grid
    this.#uniforms.slack.value = slack
  }

  /** Says what it is drawn over, as seen by a camera. */
  look(
    depths: Texture,
    things: Texture,
    unproject: Matrix4,
    width: number,
    height: number,
    haze: number,
  ) {
    this.#uniforms.depths.value = depths
    this.#uniforms.things.value = things
    this.#uniforms.unproject.value = unproject
    this.#uniforms.resolution.value.set(width, height)
    this.#uniforms.haze.value = haze
  }
}

/** Beams that are drawn at once. */
class Level {
  readonly mesh: Mesh<InstancedBufferGeometry, ShaderMaterial>
  #capacity = 0
  #attributes: Record<'origin' | 'turn' | 'tint' | 'extent', InstancedBufferAttribute>

  constructor(segments: number, material: ShaderMaterial) {
    this.mesh = new Mesh(cone(segments), material)
    this.mesh.frustumCulled = false
    this.#attributes = this.#grow(64)
  }

  set(i: number, { position, quaternion, radius, slope, length, color, gobo, tile }: Beam) {
    if (i >= this.#capacity) {
      const before = this.#attributes
      this.#attributes = this.#grow(this.#capacity * 2)
      for (const name of Object.keys(before) as (keyof typeof before)[]) {
        this.#attributes[name].array.set(before[name].array)
      }
    }
    const { origin, turn, tint, extent } = this.#attributes
    origin.setXYZW(i, position.x, position.y, position.z, radius)
    turn.setXYZW(i, quaternion.x, quaternion.y, quaternion.z, quaternion.w)
    tint.setXYZW(i, color.r, color.g, color.b, slope)
    extent.setXYZ(i, length, gobo, tile)
  }

  finish(count: number) {
    this.mesh.visible = count > 0
    this.mesh.geometry.instanceCount = count
    for (const attribute of Object.values(this.#attributes)) {
      attribute.clearUpdateRanges()
      attribute.addUpdateRange(0, count * SIZE)
      attribute.needsUpdate = true
    }
  }

  dispose() {
    this.mesh.geometry.dispose()
    this.mesh.material.dispose()
  }

  #grow(capacity: number) {
    this.#capacity = capacity
    // So that what was on the GPU is freed.
    this.mesh.geometry.dispose()
    const add = (name: string) => {
      const attribute = new InstancedBufferAttribute(new Float32Array(capacity * SIZE), SIZE)
      attribute.setUsage(DynamicDrawUsage)
      this.mesh.geometry.setAttribute(name, attribute)
      return attribute
    }
    return {
      origin: add('origin'),
      turn: add('turn'),
      tint: add('tint'),
      extent: add('extent'),
    }
  }
}

/** A closed cylinder, which the shader makes a cone. */
function cone(segments: number) {
  const points: number[] = [0, 0, 0, 0, 0, 1]
  for (let i = 0; i < segments; i++) {
    const angle = (i / segments) * Math.PI * 2
    const [x, y] = [Math.cos(angle), Math.sin(angle)]
    points.push(x, y, 0, x, y, 1)
  }
  const faces: number[] = []
  for (let i = 0; i < segments; i++) {
    const next = (i + 1) % segments
    const [a, b, c, d] = [2 + i * 2, 3 + i * 2, 2 + next * 2, 3 + next * 2]
    faces.push(a, d, b, a, c, d, 0, c, a, 1, b, d)
  }
  const geometry = new InstancedBufferGeometry()
  geometry.setAttribute('position', new Float32BufferAttribute(points, 3))
  geometry.setIndex(faces)
  return geometry
}
