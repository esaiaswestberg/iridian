export const root = document.getElementById('root')!
export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

export type Scenario = [name: string, run: () => Promise<unknown>]

export function summary(v: number[]) {
  v.sort((a, b) => a - b)
  const at = (p: number) => +(v[Math.round((v.length - 1) * p)] ?? NaN).toFixed(2)
  return { n: v.length, p50: at(0.5), p99: at(0.99), max: at(1) }
}
