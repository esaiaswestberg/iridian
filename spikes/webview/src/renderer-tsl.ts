// The new path: WebGPURenderer, with the same scene written once in TSL. It can also run on WebGL2.
// @ts-nocheck TSL's types are too deep for tsc to follow in places.
import {
  AdditiveBlending,
  Mesh,
  MeshBasicNodeMaterial,
  PlaneGeometry,
  Scene,
  WebGPURenderer,
} from 'three/webgpu'
import {
  abs,
  attribute,
  cameraPosition,
  cos,
  dot,
  float,
  Fn,
  length,
  max,
  mix,
  mx_noise_float,
  normalGeometry,
  normalize,
  positionGeometry,
  pow,
  sin,
  smoothstep,
  tan,
  uniform,
  varying,
  vec3,
} from 'three/tsl'
import { HEIGHT, REACH, type Rig } from './rig'

export async function create(
  rig: Rig,
  canvas: HTMLCanvasElement,
  width: number,
  height: number,
  dpr: number,
  forceWebGL: boolean,
) {
  const renderer = new WebGPURenderer({
    canvas,
    antialias: true,
    forceWebGL,
    powerPreference: 'high-performance',
  })
  await renderer.init()
  renderer.setPixelRatio(dpr)
  renderer.setSize(width, height)
  const scene = new Scene()
  const camera = rig.camera(width / height)
  const time = uniform(0)

  const home = attribute('home', 'vec3')
  const look = attribute('look', 'vec4')
  const aim = attribute('aim', 'vec4')
  const turn = Fn(([p]) => {
    const t = aim.y.sub(0.5).mul(1.6)
    const a = aim.x.sub(0.5).mul(3.0)
    const y = p.y.mul(cos(t)).sub(p.z.mul(sin(t)))
    const z = p.y.mul(sin(t)).add(p.z.mul(cos(t)))
    return vec3(p.x.mul(cos(a)).add(z.mul(sin(a))), y, z.mul(cos(a)).sub(p.x.mul(sin(a))))
  })
  const spread = tan(mix(float(0.03), float(0.18), aim.z))
  const tint = varying(look.yzw.mul(look.x))
  const glow = { transparent: true, depthWrite: false, blending: AdditiveBlending }

  const beam = new MeshBasicNodeMaterial(glow)
  {
    const r = spread.mul(REACH)
    const world = turn(positionGeometry.mul(vec3(r, REACH, r))).add(home)
    const vWorld = varying(world)
    const vNormal = varying(turn(normalize(vec3(normalGeometry.x, r.div(REACH), normalGeometry.z))))
    const along = varying(positionGeometry.y.negate())
    beam.positionNode = world
    const view = normalize(cameraPosition.sub(vWorld))
    let a = pow(abs(dot(normalize(vNormal), view)), 2)
      .mul(pow(float(1).sub(along), 1.5))
      .mul(0.35)
    if (rig.options.haze) {
      let h = float(0)
      for (let i = 0; i < 4; i++)
        h = h.add(
          mx_noise_float(
            vWorld
              .sub(view.mul(i * 0.15))
              .mul(1.5)
              .add(vec3(time.mul(0.3), time.mul(0.1), 0)),
          )
            .mul(0.5)
            .add(0.5),
        )
      a = a.mul(h.mul(0.3).add(0.4))
    }
    beam.colorNode = tint.mul(a)
  }
  const pool = new MeshBasicNodeMaterial(glow)
  {
    const d = turn(vec3(0, -1, 0))
    const far = float(HEIGHT).div(max(d.y.negate(), 0.2))
    const w = home.add(d.mul(far)).add(positionGeometry.mul(far).mul(spread))
    pool.positionNode = vec3(w.x, 0.01, w.z)
    pool.colorNode = tint.mul(smoothstep(1, 0.5, length(varying(positionGeometry.xz)))).mul(0.3)
  }
  const head = new MeshBasicNodeMaterial()
  head.positionNode = turn(positionGeometry).add(home)
  head.colorNode = vec3(varying(turn(normalGeometry).y).mul(0.08).add(0.12))

  const floorMaterial = new MeshBasicNodeMaterial({ color: 0x0b0d12 })
  for (const [g, m] of [
    [new PlaneGeometry(30, 24).rotateX(-Math.PI / 2), floorMaterial],
    [rig.heads(), head],
    [rig.pools(), pool],
    [rig.beams(), beam],
  ]) {
    const mesh = new Mesh(g, m)
    mesh.frustumCulled = false
    scene.add(mesh)
  }
  await renderer.compileAsync(scene, camera)
  return {
    backend: renderer.backend.isWebGPUBackend ? 'WebGPU' : 'WebGL2',
    render(t: number) {
      time.value = t
      renderer.render(scene, camera)
    },
    triangles: () => renderer.info.render.triangles,
  }
}
