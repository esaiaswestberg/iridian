import { Channel, invoke } from '@tauri-apps/api/core'
import { root, type Scenario, summary } from './harness'
import { FLOATS, Rig } from './rig'

type Kind = 'webgl' | 'tsl-webgl' | 'tsl-webgpu'

async function beams(
  kind: Kind,
  fixtures: number,
  { haze = false, inside = false, dpr = devicePixelRatio } = {},
) {
  const canvas = document.createElement('canvas')
  root.append(canvas)
  const rig = new Rig({ fixtures, haze, inside })
  const [w, h] = [innerWidth, innerHeight - 16]
  const renderer =
    kind === 'webgl'
      ? await (await import('./renderer-webgl')).create(rig, canvas, w, h, dpr)
      : await (await import('./renderer-tsl')).create(rig, canvas, w, h, dpr, kind === 'tsl-webgl')

  let frames = 0
  const channel = new Channel<ArrayBuffer>()
  channel.onmessage = (buffer) => {
    rig.apply(new Float32Array(buffer))
    frames++
  }
  const streaming = invoke('stream', {
    channel,
    bytes: fixtures * FLOATS * 4,
    hz: 60,
    seconds: 8,
    stamp: false,
  })

  const intervals: number[] = []
  let cpu = 0
  await new Promise<void>((resolve) => {
    let start = 0
    let last = 0
    const tick = (now: number) => {
      start ||= now
      const t = performance.now()
      renderer.render(now / 1000)
      // The first 1.5 s covers shader compilation.
      if (now - start > 1500) {
        intervals.push(now - last)
        cpu += performance.now() - t
      }
      last = now
      if (now - start < 7500) requestAnimationFrame(tick)
      else resolve()
    }
    requestAnimationFrame(tick)
  })
  renderer.render(5)
  const data = canvas.toDataURL('image/jpeg', 0.8)
  await invoke('screenshot', {
    name: `${kind}-${fixtures}${haze ? '-haze' : ''}${inside ? '-inside' : ''}`,
    data,
  })
  await streaming
  const mean = intervals.reduce((a, b) => a + b, 0) / intervals.length
  return {
    backend: renderer.backend,
    pixels: `${canvas.width}x${canvas.height}`,
    fps: +(1000 / mean).toFixed(1),
    interval: summary([...intervals]),
    slow: intervals.filter((i) => i > 25).length,
    cpuMs: +(cpu / intervals.length).toFixed(2),
    dataFrames: frames,
    triangles: renderer.triangles(),
  }
}

async function ipc(kilobytes: number) {
  const latency: number[] = []
  const gaps: number[] = []
  let last = 0
  const channel = new Channel<ArrayBuffer>()
  channel.onmessage = (buffer) => {
    const now = performance.timeOrigin + performance.now()
    latency.push(now - new Float64Array(buffer, 0, 1)[0]!)
    if (last) gaps.push(now - last)
    last = now
  }
  const t = performance.now()
  await invoke('stream', { channel, bytes: kilobytes * 1024, hz: 60, seconds: 5, stamp: true })
  return {
    sent: 300,
    received: latency.length,
    seconds: (performance.now() - t) / 1000,
    latency: summary(latency),
    gap: summary(gaps),
  }
}

const kinds: Kind[] = ['webgl', 'tsl-webgl', 'tsl-webgpu']
export const scenarios: Scenario[] = [
  [
    'support',
    async () => ({
      webgl2: !!document.createElement('canvas').getContext('webgl2'),
      webgpu: 'gpu' in navigator,
      adapter: !!(await (
        navigator as { gpu?: { requestAdapter(): Promise<unknown> } }
      ).gpu?.requestAdapter()),
      dpr: devicePixelRatio,
      window: `${innerWidth}x${innerHeight}`,
      agent: navigator.userAgent,
    }),
  ],
  ...kinds.flatMap((kind): Scenario[] => [
    [`${kind} 500`, () => beams(kind, 500)],
    [`${kind} 500 haze`, () => beams(kind, 500, { haze: true })],
    [`${kind} 500 inside`, () => beams(kind, 500, { inside: true })],
    [`${kind} 1000`, () => beams(kind, 1000)],
    [`${kind} 2000`, () => beams(kind, 2000)],
    [`${kind} 2000 dpr1`, () => beams(kind, 2000, { dpr: 1 })],
  ]),
  ...[16, 64, 256, 1024].map((kb): Scenario => [`ipc ${kb} KB`, () => ipc(kb)]),
]
