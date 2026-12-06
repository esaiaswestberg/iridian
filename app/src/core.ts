import { Channel, invoke } from '@tauri-apps/api/core'
import { useSyncExternalStore } from 'react'

/** What the core tells the UI. Matches `Snapshot` in src-tauri/src/state.rs. */
export interface CoreState {
  project: { name: string; path: string } | null
  /** Paths, the newest first. */
  recent: string[]
  outputs: {
    list: Output[]
    /** Whether they cannot be edited, as they come from this machine's overrides. */
    overridden: boolean
    /** Art-Net nodes that were found. */
    nodes: { ip: string; name: string }[]
  }
}

export interface Output {
  name: string
  destination: string
  universes: number[]
  enabled: boolean
  state: 'idle' | 'connected' | 'failing' | 'disabled'
  fps: number
  error: string | null
  json: OutputConfig
}

/** An output as it is written in the manifest. */
export interface OutputConfig {
  type: string
  universe?: number
  universes?: string | number[]
  startUniverse?: number
  [key: string]: unknown
}

type CoreEvent = { type: 'state'; data: CoreState }

let state: CoreState | undefined
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Connects to the core. Resolves once its state is known. */
export async function connect() {
  await new Promise<void>((resolve, reject) => {
    const channel = new Channel<CoreEvent>((event) => {
      state = event.data
      for (const listener of listeners) listener()
      resolve()
    })
    invoke('connect', { channel }).catch(reject)
  })
}

/** Part of the core's state. Parts stay the same object only until the next change of any part. */
export function useCore<T>(select: (state: CoreState) => T): T {
  return useSyncExternalStore(subscribe, () => {
    if (!state) throw new Error('Not connected to the core')
    return select(state)
  })
}

export function chooseProject() {
  void invoke('choose_project')
}

export function openProject(path: string) {
  void invoke('open_project', { path })
}

/** Changes an output in the manifest. Without `old` it is added, and without `changed` it is removed. */
export function editOutput(index: number, old: OutputConfig | null, changed: OutputConfig | null) {
  return invoke<void>('edit_output', { index, old, new: changed })
}
