// The mature path: WebGLRenderer with hand-written GLSL.
import {
  AdditiveBlending,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  Scene,
  ShaderMaterial,
  WebGLRenderer,
} from 'three'
import { HEIGHT, REACH, type Rig } from './rig'

const common = /* glsl */ `
  attribute vec3 home;
  attribute vec4 look;
  attribute vec4 aim;
  vec3 turn(vec3 p) {
    float t = (aim.y - 0.5) * 1.6, a = (aim.x - 0.5) * 3.0;
    p.yz = mat2(cos(t), sin(t), -sin(t), cos(t)) * p.yz;
    p.xz = mat2(cos(a), -sin(a), sin(a), cos(a)) * p.xz;
    return p;
  }
  float spread() { return tan(mix(0.03, 0.18, aim.z)); }`

const noise = /* glsl */ `
  float hash(vec3 p) { p = fract(p * 0.3183 + 0.1); p *= 17.0; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
  float noise(vec3 x) {
    vec3 i = floor(x), f = fract(x); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
               mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
  }`

export async function create(
  rig: Rig,
  canvas: HTMLCanvasElement,
  width: number,
  height: number,
  dpr: number,
) {
  const renderer = new WebGLRenderer({
    canvas,
    antialias: true,
    powerPreference: 'high-performance',
  })
  renderer.setPixelRatio(dpr)
  renderer.setSize(width, height)
  const scene = new Scene()
  const camera = rig.camera(width / height)
  const uniforms = { time: { value: 0 } }
  const glow = { transparent: true, depthWrite: false, blending: AdditiveBlending, uniforms }

  const beams = new Mesh(
    rig.beams(),
    new ShaderMaterial({
      ...glow,
      defines: rig.options.haze ? { HAZE: '' } : {},
      vertexShader: `${common}
      varying vec3 vNormal; varying vec3 vWorld; varying vec3 vColor; varying float vAlong;
      void main() {
        float r = ${REACH}.0 * spread();
        vec3 p = position * vec3(r, ${REACH}.0, r);
        vNormal = turn(normalize(vec3(normal.x, r / ${REACH}.0, normal.z)));
        vWorld = turn(p) + home;
        vColor = look.yzw * look.x;
        vAlong = -position.y;
        gl_Position = projectionMatrix * viewMatrix * vec4(vWorld, 1.0);
      }`,
      fragmentShader: `${noise}
      uniform float time;
      varying vec3 vNormal; varying vec3 vWorld; varying vec3 vColor; varying float vAlong;
      void main() {
        vec3 view = normalize(cameraPosition - vWorld);
        float soft = pow(abs(dot(normalize(vNormal), view)), 2.0);
        float a = soft * pow(1.0 - vAlong, 1.5) * 0.35;
        #ifdef HAZE
          float h = 0.0;
          for (int i = 0; i < 4; i++) h += noise((vWorld - view * float(i) * 0.15) * 1.5 + vec3(time * 0.3, time * 0.1, 0.0));
          a *= 0.4 + 0.3 * h;
        #endif
        gl_FragColor = vec4(vColor * a, 1.0);
      }`,
    }),
  )
  const pools = new Mesh(
    rig.pools(),
    new ShaderMaterial({
      ...glow,
      vertexShader: `${common}
      varying vec2 vAt; varying vec3 vColor;
      void main() {
        vec3 d = turn(vec3(0.0, -1.0, 0.0));
        float far = ${HEIGHT}.0 / max(-d.y, 0.2);
        vec3 w = home + d * far + position * far * spread();
        w.y = 0.01;
        vAt = position.xz; vColor = look.yzw * look.x;
        gl_Position = projectionMatrix * viewMatrix * vec4(w, 1.0);
      }`,
      fragmentShader: `varying vec2 vAt; varying vec3 vColor;
      void main() { gl_FragColor = vec4(vColor * smoothstep(1.0, 0.5, length(vAt)) * 0.3, 1.0); }`,
    }),
  )
  const heads = new Mesh(
    rig.heads(),
    new ShaderMaterial({
      vertexShader: `${common} varying vec3 vN; void main() { vN = turn(normal); gl_Position = projectionMatrix * viewMatrix * vec4(turn(position) + home, 1.0); }`,
      fragmentShader: `varying vec3 vN; void main() { gl_FragColor = vec4(vec3(0.12 + 0.08 * vN.y), 1.0); }`,
    }),
  )
  const floor = new Mesh(
    new PlaneGeometry(30, 24).rotateX(-Math.PI / 2),
    new MeshBasicMaterial({ color: 0x0b0d12 }),
  )
  for (const m of [floor, heads, pools, beams]) {
    m.frustumCulled = false
    scene.add(m)
  }
  return {
    backend: 'WebGL2',
    render(time: number) {
      uniforms.time.value = time
      renderer.render(scene, camera)
    },
    triangles: () => renderer.info.render.triangles,
  }
}
