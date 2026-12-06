import { Channel, invoke } from '@tauri-apps/api/core'
import { useSyncExternalStore } from 'react'

/** What the core tells the UI. Matches `Snapshot` in src-tauri/src/state.rs. */
export interface CoreState {
  project: { name: string; path: string } | null
  /** Paths, the newest first. */
  recent: string[]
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
