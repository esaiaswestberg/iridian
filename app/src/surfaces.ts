import { Channel, invoke } from '@tauri-apps/api/core'
import { useSyncExternalStore } from 'react'

/** Matches `SurfaceView` in src-tauri/src/surfaces.rs. */
export interface Surface {
  name: string
  /** Columns and rows. */
  grid: [number, number]
  color: string | null
  controls: ControlInfo[]
}

export interface ControlInfo {
  number: number
  id: string
  label: string
  at: [number, number]
  size: [number, number]
  key: string | null
  kind: ControlKind
}

/** Matches `ControlKind` in crates/iridian-core/src/control.rs. */
export type ControlKind =
  | { type: 'label' }
  | {
      type: 'fader'
      range: [number, number]
      default: number
      unit: string | null
      step: number | null
    }
  | {
      type: 'encoder'
      range: [number, number] | null
      default: number
      unit: string | null
      step: number
    }
  | { type: 'button'; mode: 'flash' | 'toggle' | 'trigger'; default: boolean }
  | {
      type: 'xy'
      x: [number, number]
      y: [number, number]
      default: Point
    }
  | { type: 'colorPicker'; default: LightColor }
  | { type: 'select'; options: string[]; default: string }
  | { type: 'cueStack'; stack: string }

export interface Point {
  readonly x: number
  readonly y: number
}

/** In amounts of light, from 0 to 1. */
export interface LightColor {
  readonly red: number
  readonly green: number
  readonly blue: number
  readonly emitters?: Readonly<Record<string, number>>
}

export type ControlValue = number | boolean | string | Point | LightColor

type ControlInput = { type: 'set'; value: ControlValue } | { type: 'press'; pressed: boolean }

type SurfacesEvent =
  | { type: 'surfaces'; data: Surface[] }
  | { type: 'values'; data: [control: number, value: ControlValue][] }

/** How long to ignore what the core says after a control was let go of, as it may be old. */
const SETTLE_MS = 150

let surfaces: Surface[] = []
const surfaceListeners = new Set<() => void>()

/** What each control shows. */
let shown = new Map<number, ControlValue>()
/** What the core says. The same, except while a control is being moved. */
let actual = new Map<number, ControlValue>()
/** Those that are being moved, or just have been. */
let held = new Map<number, ReturnType<typeof setTimeout> | undefined>()
const valueListeners = new Map<number, Set<() => void>>()

function show(control: number, value: ControlValue) {
  shown.set(control, value)
  for (const listener of valueListeners.get(control) ?? []) listener()
}

/** Connects to the core. */
export function connectSurfaces() {
  const channel = new Channel<SurfacesEvent>((event) => {
    if (event.type === 'surfaces') {
      surfaces = event.data
      shown = new Map()
      actual = new Map()
      held = new Map()
      for (const listener of surfaceListeners) listener()
    } else {
      for (const [control, value] of event.data) {
        actual.set(control, value)
        if (!held.has(control)) show(control, value)
      }
    }
  })
  return invoke('watch_surfaces', { channel })
}

function subscribe(listener: () => void) {
  surfaceListeners.add(listener)
  return () => surfaceListeners.delete(listener)
}

export function useSurfaces() {
  return useSyncExternalStore(subscribe, () => surfaces)
}

/**
 * Calls a function whenever a control shows another value. Unlike `useControlValue`, this has nothing
 * rendered again, which is too slow when hundreds of controls move.
 */
export function watchControl(control: number, listener: () => void) {
  let listeners = valueListeners.get(control)
  if (!listeners) valueListeners.set(control, (listeners = new Set()))
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** The value of a control. Nothing until it is known. */
export function useControlValue(control: number): ControlValue | undefined {
  return useSyncExternalStore(
    (listener) => watchControl(control, listener),
    () => shown.get(control),
  )
}

export function controlValue(control: number) {
  return shown.get(control)
}

interface Operation {
  surface: string
  id: string
  input: ControlInput
}

/** What has not been sent yet. */
let queue: Operation[] = []

function send(operation: Operation) {
  const { surface, id, input } = operation
  // Only the latest value matters.
  const last = queue.findLastIndex((o) => o.surface === surface && o.id === id)
  if (input.type === 'set' && queue[last]?.input.type === 'set') queue[last] = operation
  else queue.push(operation)
  if (queue.length > 1) return
  // Not with the next frame, as there are none while the window is hidden.
  setTimeout(() => {
    void invoke('operate_controls', { operations: queue })
    queue = []
  }, 8)
}

/** Keeps a control from showing anything but what it is set to here. */
export function hold(control: number) {
  clearTimeout(held.get(control))
  held.set(control, undefined)
}

/** Has a control show what the core says again, shortly. */
export function release(control: number) {
  clearTimeout(held.get(control))
  const timer = setTimeout(() => {
    if (held.get(control) !== timer) return
    held.delete(control)
    const value = actual.get(control)
    if (value !== undefined) show(control, value)
  }, SETTLE_MS)
  held.set(control, timer)
}

/** Sets the value of a control. */
export function setControl(surface: string, { id, number }: ControlInfo, value: ControlValue) {
  show(number, value)
  if (held.get(number) !== undefined || !held.has(number)) release(number)
  send({ surface, id, input: { type: 'set', value } })
}

/** Which buttons are being pressed here, by surface and id. */
const pressed = new Set<string>()
const pressListeners = new Map<string, Set<() => void>>()

interface ControlKey {
  surface: string
  id: string
}

const keyText = ({ surface, id }: ControlKey) => JSON.stringify([surface, id])

/** Presses a button, or lets go of it. */
export function pressControl({ surface, id }: ControlKey, press: boolean) {
  const key = keyText({ surface, id })
  if (pressed.has(key) === press) return
  if (press) pressed.add(key)
  else pressed.delete(key)
  for (const listener of pressListeners.get(key) ?? []) listener()
  send({ surface, id, input: { type: 'press', pressed: press } })
}

/** Whether a button is being pressed here. */
export function usePressed(control: ControlKey) {
  const key = keyText(control)
  return useSyncExternalStore(
    (listener) => {
      let listeners = pressListeners.get(key)
      if (!listeners) pressListeners.set(key, (listeners = new Set()))
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => pressed.has(key),
  )
}

export function allSurfaces() {
  return surfaces
}
