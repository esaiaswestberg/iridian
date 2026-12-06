// Runs one scenario per page load, reports it, and moves on to the next.
import { invoke } from '@tauri-apps/api/core'
import { type Scenario, sleep } from './harness'

const suites: Record<string, () => Promise<{ scenarios: Scenario[] }>> = {
  faders: () => import('./faders-suite'),
  beams: () => import('./beams-suite'),
}

const { scenarios } = await suites[(await invoke<string | null>('suite')) ?? 'faders']!()
const index = Number(new URLSearchParams(location.search).get('i') ?? 0)
const scenario = scenarios[index]
if (!scenario) {
  await invoke('finish')
} else {
  document.getElementById('status')!.textContent = scenario[0]
  // macOS throttles hidden windows, which makes the results meaningless.
  while (document.visibilityState !== 'visible') await sleep(100)
  let wasHidden = false
  document.addEventListener('visibilitychange', () => (wasHidden = true))
  await sleep(500)
  let result: unknown
  try {
    result = await scenario[1]()
  } catch (e) {
    result = { error: String(e), stack: (e as Error).stack }
  }
  await invoke('report', { line: JSON.stringify({ scenario: scenario[0], wasHidden, result }) })
  location.search = `?i=${index + 1}`
}
