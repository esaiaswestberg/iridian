import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import type { Vector } from '../core'

/** How a project's stage is looked at. It is kept in the project, in `.iridian/stage.json`. */
export interface StageSettings {
  cameras: SavedCamera[]
  /** Whether it is seen from above, with symbols. */
  plan: boolean
  labels: boolean
  /** Whether the plan says where fixtures are patched. */
  addresses: boolean
  /** Whether light can be seen in the air. */
  beams: boolean
  /** Whether things are in the way of light. */
  shadows: boolean
  /** How much haze there is without hazers, from 0 to 1. */
  haze: number
  /** Whether to say how fast it is drawn. */
  statistics: boolean
}

/** Where the camera is, and what it looks at. */
export interface CameraPose {
  position: Vector
  target: Vector
}

export interface SavedCamera extends CameraPose {
  name: string
}

export const defaults: StageSettings = {
  cameras: [],
  plan: false,
  labels: true,
  addresses: true,
  beams: true,
  shadows: true,
  haze: 0.35,
  statistics: false,
}

const SAVE_DELAY_MS = 250

/** Takes what it can use from a file that could have been edited. */
function parse(json: string): StageSettings {
  const read = JSON.parse(json) as Partial<Record<keyof StageSettings, unknown>> | null
  const flag = (name: 'plan' | 'labels' | 'addresses' | 'beams' | 'shadows' | 'statistics') => {
    const value = read?.[name]
    return typeof value === 'boolean' ? value : defaults[name]
  }
  const haze = read?.haze
  return {
    cameras: Array.isArray(read?.cameras) ? read.cameras.filter(isCamera) : [],
    plan: flag('plan'),
    labels: flag('labels'),
    addresses: flag('addresses'),
    beams: flag('beams'),
    shadows: flag('shadows'),
    haze: typeof haze === 'number' ? Math.min(Math.max(haze, 0), 1) : defaults.haze,
    statistics: flag('statistics'),
  }
}

function isCamera(value: unknown): value is SavedCamera {
  const { name, position, target } = (value ?? {}) as Partial<SavedCamera>
  const isVector = (value: unknown) =>
    Array.isArray(value) && value.length === 3 && value.every((n) => Number.isFinite(n))
  return typeof name === 'string' && isVector(position) && isVector(target)
}

/** How the stage of a project is looked at, as it is saved. */
export async function loadStageSettings(project: string): Promise<StageSettings> {
  const json = await invoke<string | null>('load_stage', { project })
  return json === null ? defaults : parse(json)
}

/** The settings of a project, and a function that changes some of them. */
export function useStageSettings(project: string) {
  const [settings, setSettings] = useState(defaults)
  // Nothing until they have been read, so that they are not overwritten before that.
  const latest = useRef<StageSettings>(undefined)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)

  useEffect(() => {
    let current = true
    invoke<string | null>('load_stage', { project })
      .then((json) => (json === null ? defaults : parse(json)))
      .catch((error: unknown) => {
        console.error('Could not read how the stage is looked at:', error)
        return defaults
      })
      .then((loaded) => {
        if (!current) return
        latest.current = loaded
        setSettings(loaded)
      }, console.error)
    return () => {
      current = false
    }
  }, [project])

  function change(some: Partial<StageSettings>) {
    const changed = { ...(latest.current ?? settings), ...some }
    setSettings(changed)
    if (!latest.current) return
    latest.current = changed
    clearTimeout(timer.current)
    timer.current = setTimeout(() => {
      invoke('save_stage', { project, stage: JSON.stringify(changed, null, 2) }).catch(
        (error: unknown) => console.error('Could not save how the stage is looked at:', error),
      )
    }, SAVE_DELAY_MS)
  }

  return [settings, change] as const
}
