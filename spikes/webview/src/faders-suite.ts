import { Channel, invoke } from '@tauri-apps/api/core'
import { type Implementation, wave } from './faders'
import { root, type Scenario, sleep, summary } from './harness'

const implementations: Record<string, () => Promise<{ default: Implementation }>> = {
  'react-state': () => import('./react/state'),
  'react-store': () => import('./react/store'),
  'react-direct': () => import('./react/direct'),
  solid: () => import('./solid/signals'),
}
const COUNT = 300
const SECONDS = 10

async function faders(name: string) {
  const impl = (await implementations[name]!()).default
  let t = performance.now()
  impl.mount(root, COUNT)
  void document.body.offsetHeight
  const mount = performance.now() - t

  // WebKit rounds timers to 1 ms, so time many updates together. Reading a layout property
  // forces the browser to apply styles and layout after each.
  for (let i = 0; i < 300; i++) impl.update(wave(COUNT, i))
  const cost = (layout: boolean) => {
    const N = 1500
    const t = performance.now()
    for (let i = 0; i < N; i++) {
      impl.update(wave(COUNT, i))
      if (layout) void document.body.offsetHeight
    }
    return +((performance.now() - t) / N).toFixed(3)
  }
  const script = cost(false)
  const withLayout = cost(true)

  // Then at a real 44 Hz pace from Rust.
  const update: number[] = []
  const intervals: number[] = []
  let last = 0
  let running = true
  const raf = (now: number) => {
    if (last) intervals.push(now - last)
    last = now
    if (running) requestAnimationFrame(raf)
  }
  requestAnimationFrame(raf)
  const channel = new Channel<ArrayBuffer>()
  channel.onmessage = (buffer) => {
    const t = performance.now()
    impl.update(new Float32Array(buffer))
    void document.body.offsetHeight
    update.push(performance.now() - t)
  }
  await invoke('stream', { channel, bytes: COUNT * 4, hz: 44, seconds: SECONDS, stamp: false })
  running = false
  const shown = document.querySelectorAll('.fill').length
  return {
    mountMs: mount,
    shown,
    scriptMs: script,
    withLayoutMs: withLayout,
    paced: summary(update),
    overBudget: update.filter((u) => u > 8).length,
    raf: summary(intervals),
    slowFrames: intervals.filter((i) => i > 25).length,
  }
}

async function embed(name: string) {
  const { diagnostics } = await import('./embed')
  const done = diagnostics()
  const t = performance.now()
  const mod = name === 'react' ? await import('./react/embed') : await import('./solid/embed')
  const unmount = mod.default(root)
  const diagnostic = await done
  const ms = performance.now() - t
  const result = {
    editor: !!root.querySelector('.monaco-editor'),
    canvas: !!root.querySelector('canvas'),
    diagnostic,
    msToDiagnostic: ms,
  }
  unmount()
  await sleep(200)
  return { ...result, cleanUnmount: root.childElementCount === 0 }
}

export const scenarios: Scenario[] = [
  ...[1, 2].flatMap((round) =>
    Object.keys(implementations).map((n) => [`${n} #${round}`, () => faders(n)] as Scenario),
  ),
  ['embed react', () => embed('react')],
  ['embed solid', () => embed('solid')],
]
