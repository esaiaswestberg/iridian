import {
  type Camera,
  DepthTexture,
  GLSL3,
  HalfFloatType,
  Matrix4,
  Mesh,
  PlaneGeometry,
  type Scene,
  Scene as ThreeScene,
  ShaderMaterial,
  type Texture,
  Uniform,
  UnsignedIntType,
  WebGLRenderTarget,
  type WebGLRenderer,
} from 'three'
import type { Beams } from './beams'

/** How much smaller the picture of the beams is. They are soft, so it can hardly be told. */
const BEAMS = 0.5

const vertexShader = /* glsl */ `
out vec2 vUv;
void main() {
  vUv = uv;
  gl_Position = vec4(position.xy, 0.0, 1.0);
}
`

const fragmentShader = /* glsl */ `
uniform sampler2D things;
uniform sampler2D beams;
in vec2 vUv;
out vec4 color;

/** So that gradients have no steps. */
float noise() {
  return fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
}

void main() {
  // Light that is too bright for the screen keeps its colour, instead of being cut off.
  vec3 light = texture(beams, vUv).rgb;
  float brightest = max(max(light.r, light.g), max(light.b, 1e-4));
  light *= (1.0 - exp(-brightest)) / brightest;
  vec3 linear = texture(things, vUv).rgb + light;
  vec3 encoded = mix(12.92 * linear, 1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, linear));
  color = vec4(encoded + noise() / 255.0, 1.0);
}
`

/** Draws things, and the beams over them. */
export class Picture {
  readonly #renderer: WebGLRenderer
  readonly #things: WebGLRenderTarget
  readonly #beams: WebGLRenderTarget
  readonly #beamScene = new ThreeScene()
  readonly #screen: ThreeScene
  readonly #unproject = new Matrix4()
  readonly #quad: Mesh<PlaneGeometry, ShaderMaterial>

  constructor(renderer: WebGLRenderer, beams: Beams) {
    this.#renderer = renderer
    this.#things = new WebGLRenderTarget(1, 1, { samples: 4, type: HalfFloatType })
    this.#things.depthTexture = new DepthTexture(1, 1, UnsignedIntType)
    this.#beams = new WebGLRenderTarget(1, 1, { type: HalfFloatType, depthBuffer: false })
    this.#beamScene.add(beams.group)
    const uniforms = {
      things: new Uniform<Texture>(this.#things.texture),
      beams: new Uniform<Texture>(this.#beams.texture),
    }
    this.#quad = new Mesh(
      new PlaneGeometry(2, 2),
      new ShaderMaterial({
        glslVersion: GLSL3,
        uniforms,
        vertexShader,
        fragmentShader,
        depthTest: false,
        depthWrite: false,
      }),
    )
    this.#quad.frustumCulled = false
    this.#screen = new ThreeScene().add(this.#quad)
  }

  /** In pixels. */
  setSize(width: number, height: number) {
    this.#things.setSize(width, height)
    this.#beams.setSize(Math.ceil(width * BEAMS), Math.ceil(height * BEAMS))
  }

  get height() {
    return this.#beams.height
  }

  /** `haze` is how much there is of it, or nothing if beams are not to be seen. */
  draw(scene: Scene, camera: Camera, beams: Beams, haze: number | undefined) {
    const renderer = this.#renderer
    renderer.setRenderTarget(this.#things)
    renderer.render(scene, camera)

    renderer.setRenderTarget(this.#beams)
    renderer.setClearColor(0, 1)
    renderer.clear()
    if (haze !== undefined && this.#things.depthTexture) {
      this.#unproject.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse).invert()
      const { width, height } = this.#beams
      beams.look(this.#things.depthTexture, this.#unproject, width, height, haze)
      renderer.render(this.#beamScene, camera)
    }

    renderer.setRenderTarget(null)
    renderer.render(this.#screen, camera)
  }

  dispose() {
    this.#things.dispose()
    this.#beams.dispose()
    this.#quad.geometry.dispose()
    this.#quad.material.dispose()
  }
}
