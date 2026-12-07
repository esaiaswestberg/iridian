import { bridge } from './bridge'

/** A position in metres, or a rotation in degrees. */
export interface Vector {
  readonly x: number
  readonly y: number
  readonly z: number
}

/** A vector can be written as `[x, y, z]`, too. */
export type VectorInput = Vector | readonly [x: number, y: number, z: number]

export function vector(input: VectorInput, what: string): Vector {
  const parts: readonly unknown[] = Array.isArray(input)
    ? (input as readonly unknown[])
    : [(input as Vector | null)?.x, (input as Vector | null)?.y, (input as Vector | null)?.z]
  if (parts.length !== 3 || !parts.every((part) => Number.isFinite(part))) {
    throw new TypeError(
      `${what} must be three numbers, as [x, y, z], not ${bridge().inspect(input)}`,
    )
  }
  const [x, y, z] = parts as [number, number, number]
  return { x, y, z }
}

export function add(a: Vector, b: Vector): Vector {
  return { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

export function distance(a: Vector, b: Vector): number {
  return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z)
}

/**
 * Rotates a point around the origin: around its own Y axis, then X, then Z. This is what three.js
 * calls the order YXZ. See docs/adr/0008-coordinate-system.md.
 */
export function rotate({ x, y, z }: Vector, rotation: Vector): Vector {
  // Turning around one's own axes in one order is turning around fixed axes in the reverse order.
  ;[x, y] = turn(x, y, rotation.z)
  ;[y, z] = turn(y, z, rotation.x)
  ;[z, x] = turn(z, x, rotation.y)
  return { x, y, z }
}

function turn(a: number, b: number, degrees: number): [number, number] {
  const radians = (degrees * Math.PI) / 180
  const [sin, cos] = [Math.sin(radians), Math.cos(radians)]
  return [a * cos - b * sin, a * sin + b * cos]
}
