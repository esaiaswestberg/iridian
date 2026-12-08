import { type Camera, Vector3 } from 'three'
import type { SceneFixture } from '../core'

/** How far below a fixture its label is, in points. */
const OFFSET = 14

const point = new Vector3()

/** Writes the names of fixtures where they are. */
export function drawLabels(
  canvas: HTMLCanvasElement,
  camera: Camera,
  fixtures: readonly SceneFixture[],
) {
  const context = canvas.getContext('2d')
  if (!context) return
  const scale = canvas.width / (canvas.clientWidth || 1)
  const [width, height] = [canvas.width / scale, canvas.height / scale]
  context.setTransform(scale, 0, 0, scale, 0, 0)
  context.clearRect(0, 0, width, height)
  if (fixtures.length === 0) return
  context.font = '11px system-ui, sans-serif'
  context.textAlign = 'center'
  context.lineWidth = 3
  context.lineJoin = 'round'
  context.strokeStyle = '#0b0d12'
  context.fillStyle = '#b9c1d1'
  for (const { name, position } of fixtures) {
    point.set(...position).project(camera)
    const behind = point.z > 1 || Math.abs(point.x) > 1.1 || Math.abs(point.y) > 1.1
    if (behind) continue
    const [x, y] = [((point.x + 1) / 2) * width, ((1 - point.y) / 2) * height + OFFSET]
    context.strokeText(name, x, y)
    context.fillText(name, x, y)
  }
}
