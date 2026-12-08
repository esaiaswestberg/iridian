import { type Camera, Vector3 } from 'three'
import type { SceneFixture } from '../core'
import { SELECTED, clean } from './plan'

/** How far below a fixture its label is, in points. */
const OFFSET = 14

const point = new Vector3()

/** Writes the names of fixtures where they are. */
export function drawLabels(
  canvas: HTMLCanvasElement,
  camera: Camera,
  fixtures: readonly SceneFixture[],
  selected: ReadonlySet<string>,
) {
  const clear = clean(canvas)
  if (!clear || fixtures.length === 0) return
  const { context, width, height } = clear
  context.font = '11px system-ui, sans-serif'
  context.textAlign = 'center'
  context.textBaseline = 'alphabetic'
  context.lineWidth = 3
  context.lineJoin = 'round'
  context.strokeStyle = '#0b0d12'
  for (const { id, name, position } of fixtures) {
    point.set(...position).project(camera)
    const behind = point.z > 1 || Math.abs(point.x) > 1.1 || Math.abs(point.y) > 1.1
    if (behind) continue
    const [x, y] = [((point.x + 1) / 2) * width, ((1 - point.y) / 2) * height + OFFSET]
    context.fillStyle = selected.has(id) ? SELECTED : '#b9c1d1'
    context.strokeText(name, x, y)
    context.fillText(name, x, y)
  }
}
