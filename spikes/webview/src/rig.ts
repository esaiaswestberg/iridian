// The scene both renderers draw: moving heads hung in rows, aimed and coloured by streamed data.
import {
  ConeGeometry,
  CircleGeometry,
  BoxGeometry,
  type BufferGeometry,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  PerspectiveCamera,
} from 'three'

/** intensity, r, g, b, pan, tilt, zoom, spare: all 0 to 1. */
export const FLOATS = 8
export const HEIGHT = 7
export const REACH = 10

export interface Options {
  fixtures: number
  /** Adds animated noise to the beams, as drifting haze. */
  haze: boolean
  /** Puts the camera among the beams, so that they fill the screen. */
  inside: boolean
}

export class Rig {
  readonly home: InstancedBufferAttribute
  readonly look: InstancedBufferAttribute
  readonly aim: InstancedBufferAttribute

  constructor(readonly options: Options) {
    const n = options.fixtures
    const perRow = Math.ceil(n / 10)
    const home = new Float32Array(n * 3)
    for (let i = 0; i < n; i++) {
      home[i * 3] = -10 + (20 * (i % perRow)) / (perRow - 1)
      home[i * 3 + 1] = HEIGHT
      home[i * 3 + 2] = -8 + Math.floor(i / perRow)
    }
    this.home = new InstancedBufferAttribute(home, 3)
    this.look = new InstancedBufferAttribute(new Float32Array(n * 4), 4)
    this.aim = new InstancedBufferAttribute(new Float32Array(n * 4), 4)
  }

  /** Unpacks one visual frame into the two instance buffers. */
  apply(frame: Float32Array) {
    const look = this.look.array
    const aim = this.aim.array
    for (let i = 0, n = this.options.fixtures; i < n; i++)
      for (let k = 0; k < 4; k++) {
        look[i * 4 + k] = frame[i * FLOATS + k]!
        aim[i * 4 + k] = frame[i * FLOATS + 4 + k]!
      }
    this.look.needsUpdate = true
    this.aim.needsUpdate = true
  }

  private instanced(base: BufferGeometry) {
    const g = new InstancedBufferGeometry()
    g.index = base.index
    for (const name of ['position', 'normal'] as const)
      g.setAttribute(name, base.getAttribute(name))
    g.setAttribute('home', this.home)
    g.setAttribute('look', this.look)
    g.setAttribute('aim', this.aim)
    g.instanceCount = this.options.fixtures
    return g
  }

  /** A unit cone with its tip at the origin, opening downwards. */
  beams = () => this.instanced(new ConeGeometry(1, 1, 32, 1, true).translate(0, -0.5, 0))
  heads = () => this.instanced(new BoxGeometry(0.25, 0.35, 0.25))
  pools = () => this.instanced(new CircleGeometry(1, 24).rotateX(-Math.PI / 2))

  camera(aspect: number) {
    const camera = new PerspectiveCamera(55, aspect, 0.1, 100)
    if (this.options.inside) {
      camera.position.set(0, 1.5, -1)
      camera.lookAt(0, 5, -8)
    } else {
      camera.position.set(0, 3, 13)
      camera.lookAt(0, 3.5, -2)
    }
    return camera
  }
}
