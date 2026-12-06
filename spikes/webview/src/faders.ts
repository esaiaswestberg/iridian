// What each framework implementation provides, and the data that drives it.

export interface Implementation {
  /** Mounts the faders, synchronously. */
  mount(root: HTMLElement, count: number): void
  /** Applies one frame of values to the DOM, synchronously. */
  update(values: Float32Array): void
}

export const scale = (v: number) => `scaleY(${v})`
export const text = (v: number) => String(Math.round(v * 100))

export function wave(count: number, frame: number, out = new Float32Array(count)) {
  for (let i = 0; i < count; i++) out[i] = 0.5 + 0.5 * Math.sin(frame * 0.1 + i * 0.3)
  return out
}
