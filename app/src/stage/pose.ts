import { Euler, MathUtils, Quaternion, Vector3 } from 'three'
import type { Vector } from '../core'

/** Where something is, and how it is turned. */
export interface Pose {
  position: Vector3
  quaternion: Quaternion
}

/** What a rotation in degrees means: around its own Y axis, then X, then Z. See docs/adr/0008-coordinate-system.md. */
export function rotation([x, y, z]: Vector): Quaternion {
  const [rx, ry, rz] = [x, y, z].map(MathUtils.degToRad) as Vector
  return new Quaternion().setFromEuler(new Euler(rx, ry, rz, 'YXZ'))
}

export function poseOf(of: { position: Vector; rotation: Vector }): Pose {
  return { position: new Vector3(...of.position), quaternion: rotation(of.rotation) }
}
