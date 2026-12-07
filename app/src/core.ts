import { Channel, invoke } from '@tauri-apps/api/core'
import { useSyncExternalStore } from 'react'

/** What the core tells the UI. Matches `Snapshot` in src-tauri/src/state.rs. */
export interface CoreState {
  project: { name: string; path: string } | null
  /** Paths, the newest first. */
  recent: string[]
  engine: {
    /** Nothing until it has been measured. */
    fps: number | null
    /** Frames that were late or never ran, since the project was opened. */
    late: number
  } | null
  script: {
    state: 'loading' | 'running' | 'failed' | 'stopped'
    /** How long the last successful load took, in milliseconds. */
    loadTime: number | null
  } | null
  outputs: {
    list: Output[]
    /** Whether they cannot be edited, as they come from this machine's overrides. */
    overridden: boolean
    /** Art-Net nodes that were found. */
    nodes: { ip: string; name: string }[]
  }
  blackout: boolean
  /** Whether any output may send. */
  outputsEnabled: boolean
  /** The universes in use. */
  universes: number[]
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

export type LogLevel = 'debug' | 'info' | 'warn' | 'error'

export interface Location {
  file: string
  line: number
  column: number
}

export interface LogRecord {
  number: number
  /** Milliseconds since 1970. */
  time: number
  source: 'iridian' | 'script'
  level: LogLevel
  message: string
  location: Location | null
}

/** Older records are forgotten. */
const LOG_CAPACITY = 2000

type CoreEvent = { type: 'state'; data: CoreState } | { type: 'log'; data: LogRecord[] }

let state: CoreState | undefined
let log: LogRecord[] = []
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function notify() {
  for (const listener of listeners) listener()
}

/** Connects to the core. Resolves once its state is known. */
export async function connect() {
  await new Promise<void>((resolve, reject) => {
    const channel = new Channel<CoreEvent>((event) => {
      if (event.type === 'state') state = event.data
      else log = [...log, ...event.data].slice(-LOG_CAPACITY)
      notify()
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

/** What has been logged, oldest first. */
export function useLog() {
  return useSyncExternalStore(subscribe, () => log)
}

export function clearLog() {
  log = []
  notify()
}

/** Opens a place in the project's code in an editor. */
export function openLocation({ file, line, column }: Location) {
  invoke('open_location', { file, line, column }).catch((error: unknown) => {
    console.error('Could not open the file:', error)
  })
}

export interface ChannelOwner {
  /** Its id. */
  fixture: string
  channel: string
  attribute: string | null
  /** Which of the fixture's channels it is, from 1. */
  position: number
  /** How many channels the fixture has. */
  footprint: number
}

/** The fixture that uses a channel, counted from 0. */
export function channelOwner(universe: number, channel: number) {
  return invoke<ChannelOwner | null>('channel_owner', { universe, channel })
}

/** Calls back with a universe's values many times a second. Returns a function that stops it. */
export function watchUniverse(universe: number, onValues: (values: Uint8Array) => void) {
  const channel = new Channel<ArrayBuffer>((values) => onValues(new Uint8Array(values)))
  invoke('watch_universe', { universe, channel }).catch((error: unknown) => {
    console.error('Could not watch the universe:', error)
  })
  return () => {
    channel.onmessage = () => {}
    void invoke('unwatch_universe', { channel: channel.id })
  }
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

/** Enables or disables an output, at once and in the manifest. */
export function setOutputEnabled(index: number, old: OutputConfig, enabled: boolean) {
  void invoke('set_output_enabled', { index, old, enabled })
}

export function setBlackout(on: boolean) {
  void invoke('set_blackout', { on })
}

/** Enables or disables all outputs at once. */
export function setOutputsEnabled(enabled: boolean) {
  void invoke('set_outputs_enabled', { enabled })
}
