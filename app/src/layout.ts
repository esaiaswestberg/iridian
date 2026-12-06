import { invoke } from '@tauri-apps/api/core'
import type { DockviewApi, SerializedDockview } from 'dockview-react'
import { applyDefaultLayout } from './panels'

const SAVE_DELAY_MS = 250

export async function loadLayout(): Promise<SerializedDockview | null> {
  try {
    const json = await invoke<string | null>('load_layout')
    return json === null ? null : (JSON.parse(json) as SerializedDockview)
  } catch (error) {
    console.error('Could not load the saved layout:', error)
    return null
  }
}

/** Applies the saved layout, or the default if there is none or it is invalid. */
export function restoreLayout(api: DockviewApi, saved: SerializedDockview | null) {
  if (saved) {
    try {
      api.fromJSON(saved)
      return
    } catch (error) {
      console.error('Ignoring an invalid saved layout:', error)
    }
  }
  applyDefaultLayout(api)
}

/** Saves the layout shortly after each change. */
export function autosaveLayout(api: DockviewApi) {
  let timer: ReturnType<typeof setTimeout> | undefined
  api.onDidLayoutChange(() => {
    clearTimeout(timer)
    timer = setTimeout(() => {
      invoke('save_layout', { layout: JSON.stringify(api.toJSON()) }).catch((error: unknown) => {
        console.error('Could not save the layout:', error)
      })
    }, SAVE_DELAY_MS)
  })
}
