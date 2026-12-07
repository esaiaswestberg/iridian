// Apart from the editor, which is loaded only when it is needed.

import type { Location } from '../core'

let show: (() => void) | undefined
let wanted: Location | undefined
const listeners = new Set<() => void>()

/** Sets how to bring the Editor panel to the front. */
export function onShowEditor(callback: () => void) {
  show = callback
}

/** Shows a place in the project's code in the editor. */
export function openLocation(location: Location) {
  // That is code of Iridian itself.
  if (location.file.includes('://')) return
  wanted = location
  show?.()
  for (const listener of listeners) listener()
}

/** The place that was asked for last, once. */
export function takeLocation() {
  const location = wanted
  wanted = undefined
  return location
}

export function onLocation(listener: () => void) {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}
