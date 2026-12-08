import { type Camera, Color, Vector3 } from 'three'
import type { SceneFixture, Shape } from '../core'
import { cellSize, sizeOf } from './bodies'
import type { LightFrame } from './frame'
import { poseOf } from './pose'
import { type RigLight, glow } from './rig'

/** Symbols are no smaller than this, in points. */
const SMALLEST = 14
/** How far apart labels are from what they are of, and from others. */
const GAP = 3
const LINE = 12

const bodyColor = '#2a3142'
const lineColor = '#9aa5bd'
/** That of what is selected. */
export const SELECTED = '#ffb84d'
/** That of a lamp that is dark. */
const lampColor = new Color(0x0d1017)

type Context = CanvasRenderingContext2D

/** Traces a shape in a square from -0.5 to 0.5. The front is at the top. */
type Trace = (context: Context) => void

interface Symbol {
  body: Trace
  /** What has the colour of the light. */
  lamp?: Trace
  /** Other lines. */
  mark?: Trace
}

const box: Trace = (context) => context.rect(-0.5, -0.5, 1, 1)

const circle =
  (x: number, y: number, radius: number): Trace =>
  (context) => {
    context.moveTo(x + radius, y)
    context.arc(x, y, radius, 0, Math.PI * 2)
  }

const polygon =
  (...points: [number, number][]): Trace =>
  (context) => {
    points.forEach(([x, y], i) => (i === 0 ? context.moveTo(x, y) : context.lineTo(x, y)))
    context.closePath()
  }

const all =
  (...traces: Trace[]): Trace =>
  (context) => {
    for (const trace of traces) trace(context)
  }

const symbols: Record<Shape, Symbol> = {
  par: {
    body: polygon([-0.3, 0.5], [0.3, 0.5], [0.5, -0.5], [-0.5, -0.5]),
    lamp: circle(0, -0.12, 0.26),
  },
  'moving-head': { body: box, lamp: circle(0, 0, 0.36) },
  // Its mirror is in front of it.
  scanner: {
    body: polygon([-0.5, 1], [0.5, 1], [0.5, 0.2], [0.2, 0], [-0.2, 0], [-0.5, 0.2]),
    lamp: polygon([-0.3, 0.1], [0.3, 0.1], [0, -0.2]),
  },
  bar: { body: box, lamp: (context) => context.rect(-0.45, -0.3, 0.9, 0.6) },
  strobe: {
    body: box,
    lamp: polygon([0.1, -0.4], [-0.25, 0.08], [0, 0.08], [-0.1, 0.4], [0.25, -0.1], [0, -0.1]),
  },
  blinder: { body: box, lamp: all(circle(-0.24, 0, 0.2), circle(0.24, 0, 0.2)) },
  hazer: {
    body: box,
    mark: all(circle(-0.2, 0.08, 0.14), circle(0.2, 0.08, 0.14), circle(0, -0.1, 0.16)),
  },
  smoke: { body: box, mark: all(circle(0, 0.15, 0.2), circle(0, -0.2, 0.1)) },
  dimmer: { body: circle(0, 0, 0.5), lamp: circle(0, 0, 0.3) },
  other: {
    body: polygon([0, -0.55], [0.55, 0], [0, 0.55], [-0.55, 0]),
    lamp: circle(0, 0, 0.24),
  },
}

const point = new Vector3()
const color = new Color()

/** A canvas that is drawn on in points. */
export function clean(canvas: HTMLCanvasElement) {
  const context = canvas.getContext('2d')
  if (!context) return undefined
  const scale = canvas.width / (canvas.clientWidth || 1)
  const [width, height] = [canvas.width / scale, canvas.height / scale]
  context.setTransform(scale, 0, 0, scale, 0, 0)
  context.clearRect(0, 0, width, height)
  return { context, width, height }
}

/** How a fixture is drawn. */
interface Placed {
  fixture: SceneFixture
  /** The middle, in points. */
  x: number
  y: number
  /** In points. */
  size: [across: number, along: number]
  /** How far it is turned clockwise, in radians. */
  angle: number
  /** How many points a metre is on it. */
  scale: number
}

function placed(
  fixture: SceneFixture,
  camera: Camera,
  width: number,
  height: number,
): Placed | undefined {
  point.set(...fixture.position).project(camera)
  if (Math.abs(point.x) > 1.2 || Math.abs(point.y) > 1.2) return undefined
  const [x, y] = [((point.x + 1) / 2) * width, ((1 - point.y) / 2) * height]
  const metre = (camera.projectionMatrix.elements[5] * height) / 2
  const [wide, , deep] = sizeOf(fixture)
  const isSquare = fixture.cells.length === 0 && square.has(fixture.shape)
  const [across, along] = isSquare ? [Math.max(wide, deep), Math.max(wide, deep)] : [wide, deep]
  const scale = Math.max(metre, SMALLEST / Math.max(across, along, 0.01))
  // Less if it is upright.
  point.set(1, 0, 0).applyQuaternion(poseOf(fixture).quaternion)
  const seen = across * (fixture.cells.length > 0 ? Math.hypot(point.x, point.z) : 1)
  const size: Placed['size'] = [
    Math.max(seen * scale, SMALLEST / 2),
    Math.max(along * scale, SMALLEST / 2),
  ]
  return { fixture, x, y, size, angle: angleOf(fixture), scale }
}

/** Those whose symbols are as wide as they are long. */
const square = new Set<Shape>(['moving-head', 'hazer', 'smoke', 'dimmer', 'other'])

/** Those that point where all of them does. */
const aimed = new Set<Shape>(['par', 'dimmer', 'strobe', 'blinder', 'other'])

/** Which way it faces, as seen from above. */
function angleOf(fixture: SceneFixture): number {
  const { quaternion } = poseOf(fixture)
  if (fixture.cells.length === 0 && aimed.has(fixture.shape)) {
    point.set(0, -1, 0).applyQuaternion(quaternion)
    if (Math.hypot(point.x, point.z) > 0.2) return Math.atan2(point.x, -point.z)
  }
  point.set(0, 0, 1).applyQuaternion(quaternion)
  if (Math.hypot(point.x, point.z) > 0.2) return Math.atan2(point.x, -point.z)
  // The front is above or below.
  point.set(1, 0, 0).applyQuaternion(quaternion)
  return Math.atan2(point.z, point.x) + Math.PI
}

/** The fixture whose symbol is at a place, in points from the top left. */
export function symbolAt(
  x: number,
  y: number,
  camera: Camera,
  fixtures: readonly SceneFixture[],
  width: number,
  height: number,
): SceneFixture | undefined {
  // The last one is on top.
  return fixtures.findLast((fixture) => {
    const place = placed(fixture, camera, width, height)
    if (!place) return false
    const [dx, dy] = [x - place.x, y - place.y]
    const [sin, cos] = [Math.sin(place.angle), Math.cos(place.angle)]
    const [across, along] = [dx * cos + dy * sin, dy * cos - dx * sin]
    const [wide, deep] = place.size.map((size) => size / 2 + GAP) as [number, number]
    return Math.abs(across) <= wide && Math.abs(along) <= deep
  })
}

/** Draws a symbol for each fixture, in the colour of its light. */
export function drawSymbols(
  canvas: HTMLCanvasElement,
  camera: Camera,
  fixtures: readonly SceneFixture[],
  lights: readonly RigLight[],
  frame: LightFrame | undefined,
  selected: ReadonlySet<string>,
) {
  const clear = clean(canvas)
  if (!clear) return
  const { context, width, height } = clear
  context.lineJoin = 'round'
  const lamp = ({ offset }: RigLight) => glow(color, frame, offset).add(lampColor).getStyle()
  let next = 0
  for (const fixture of fixtures) {
    const own = lights.slice(next, next + fixture.lights.length)
    next += fixture.lights.length
    const place = placed(fixture, camera, width, height)
    if (!place) continue
    const { x, y, angle, size, scale } = place
    const symbol = symbols[fixture.shape]
    const trace = (what: Trace) => {
      context.save()
      context.translate(x, y)
      context.rotate(angle)
      context.scale(...size)
      context.beginPath()
      what(context)
      // Without it, so that lines are as thick everywhere.
      context.restore()
    }
    const [first] = own
    context.strokeStyle = selected.has(fixture.id) ? SELECTED : lineColor
    context.lineWidth = selected.has(fixture.id) ? 2.5 : 1.25
    trace(symbol.body)
    context.fillStyle = bodyColor
    context.fill()
    context.stroke()
    context.lineWidth = 0.75
    if (fixture.cells.length > 0) {
      const cell = Math.max(cellSize(fixture) * scale, 2)
      const { quaternion } = poseOf(fixture)
      own.forEach((light, i) => {
        const at = fixture.cells[fixture.lights[i] ?? -1]
        point.set(...(at?.position ?? [0, 0, 0])).applyQuaternion(quaternion)
        context.fillStyle = lamp(light)
        context.save()
        context.translate(x + point.x * scale, y + point.z * scale)
        context.rotate(angle)
        context.fillRect(-cell / 2, -cell / 2, cell, cell)
        context.restore()
      })
    } else if (symbol.lamp && first) {
      trace(symbol.lamp)
      context.fillStyle = lamp(first)
      context.fill()
      context.stroke()
    }
    if (symbol.mark) {
      trace(symbol.mark)
      context.stroke()
    }
  }
}

/** Writes what fixtures are called, and where they are patched. Those that would be over others are left out. */
export function drawPlanLabels(
  canvas: HTMLCanvasElement,
  camera: Camera,
  fixtures: readonly SceneFixture[],
  { labels, addresses }: { labels: boolean; addresses: boolean },
  selected: ReadonlySet<string>,
) {
  const clear = clean(canvas)
  if (!clear) return
  const { context, width, height } = clear
  context.textAlign = 'center'
  context.textBaseline = 'top'
  context.lineWidth = 3
  context.lineJoin = 'round'
  context.strokeStyle = '#0b0d12'
  const places = fixtures.flatMap((fixture) => placed(fixture, camera, width, height) ?? [])
  // By symbols, to begin with.
  const taken: [left: number, top: number, right: number, bottom: number][] = places.map(
    ({ x, y, size }) => {
      const half = Math.min(...size) / 2
      return [x - half, y - half, x + half, y + half]
    },
  )
  for (const place of places) {
    const { fixture } = place
    const lines: [text: string, font: string, color: string][] = []
    if (labels)
      lines.push([
        fixture.name,
        '11px system-ui, sans-serif',
        selected.has(fixture.id) ? SELECTED : '#d5dbe8',
      ])
    if (addresses) {
      const { universe, address } = fixture
      lines.push([`${universe}.${address}`, '10px ui-monospace, monospace', '#8d98b3'])
    }
    if (lines.length === 0) return
    const half = Math.max(
      ...lines.map(([text, font]) => {
        context.font = font
        return context.measureText(text).width / 2
      }),
    )
    const { x, angle, size } = place
    const [across, along] = size
    const below = (Math.abs(Math.sin(angle)) * across + Math.abs(Math.cos(angle)) * along) / 2
    const top = place.y + below + GAP
    const bottom = top + lines.length * LINE
    const [left, right] = [x - half - GAP, x + half + GAP]
    if (taken.some(([l, t, r, b]) => left < r && l < right && top < b && t < bottom)) continue
    taken.push([left, top, right, bottom])
    lines.forEach(([text, font, color], i) => {
      context.font = font
      context.fillStyle = color
      context.strokeText(text, x, top + i * LINE)
      context.fillText(text, x, top + i * LINE)
    })
  }
}
