import { Channel, invoke } from '@tauri-apps/api/core'

/**
 * What all lights are doing, as sent by the core: a header and then as many numbers for each light.
 * Matches src-tauri/src/visual.rs.
 */
export type LightFrame = Float32Array

/** How many numbers the header has. */
export const HEADER = 4

/** Where they are in the header. */
export const header = {
  /** The id of the scene that this is about. */
  scene: 0,
  /** How much the hazers put out, from 0 to 1. */
  haze: 1,
} as const

/** How many numbers there are for a light. */
export const FLOATS = 12

/** Where they are among the numbers of a light. */
export const light = {
  /** From 0 to 1. */
  intensity: 0,
  /** In amounts of light, from 0 to 1. */
  red: 1,
  green: 2,
  blue: 3,
  /** In degrees. */
  pan: 4,
  tilt: 5,
  /** How wide the beam is, in degrees. */
  angle: 6,
  /** Its number among the fixture's gobos, from 1, or 0. */
  gobo: 7,
  /** Its number among the fixture's prisms, from 1, or 0. */
  prism: 8,
  /** How fast and which way that turns, from -1 to 1. */
  prismRotation: 9,
  /** Flashes per second, or 0. */
  strobe: 10,
} as const

/** Lets the core know that a frame has been shown. Without that, it stops sending more. */
export type Shown = () => void

/** Calls back with what all lights are doing whenever that changes. Returns a function that stops it. */
export function watchLights(onFrame: (frame: LightFrame, shown: Shown) => void) {
  let count = 0
  const channel = new Channel<ArrayBuffer>((buffer) => {
    const number = ++count
    onFrame(new Float32Array(buffer), () => {
      void invoke('lights_shown', { channel: channel.id, count: number })
    })
  })
  invoke('watch_lights', { channel }).catch((error: unknown) => {
    console.error('Could not watch the lights:', error)
  })
  return () => {
    channel.onmessage = () => {}
    void invoke('unwatch_lights', { channel: channel.id })
  }
}
