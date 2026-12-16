import { Channel, invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { useSyncExternalStore } from 'react'
import type { LightColor } from './surfaces'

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
    /** How long the engine takes for a frame, and has for one, in tenths of a millisecond. */
    work: { average: number; p99: number; worst: number; period: number }
  } | null
  script: {
    state: 'loading' | 'running' | 'failed' | 'stopped'
    /** How long the last successful load took, in milliseconds. */
    loadTime: number | null
    /** How long the code takes to compute a frame, in tenths of a millisecond. */
    frameTime: number
    /** How many type errors the code has. */
    typeErrors: number
  } | null
  outputs: {
    list: Output[]
    /** Whether they cannot be edited, as they come from this machine's overrides. */
    overridden: boolean
    /** Art-Net nodes that were found. */
    nodes: { ip: string; name: string }[]
  }
  blackout: boolean
  lock: {
    /** Whether changes to files wait until they are applied. */
    locked: boolean
    /** The files that have changed since. */
    pending: string[]
    /** Whether changes are being checked, to be applied. */
    applying: boolean
    /** Why changes were not applied. */
    problems: { message: string; location: Location | null }[]
  }
  /** Whether any output may send. */
  outputsEnabled: boolean
  /** The universes in use. */
  universes: number[]
  /** Set if Iridian has ended unexpectedly. */
  recovery: {
    /** In milliseconds since 1970, if that is known. */
    time: number | null
    project: string | null
    /** Whether the show has been restored. */
    restored: boolean
    /** Whether the transport was paused instead of carrying on. */
    paused: boolean
    report: string | null
  } | null
  settings: {
    /** The keys for each, such as `Control+Alt+Super+KeyB`. */
    shortcuts: Record<ShortcutAction, string | null>
    theme: Theme
    /** How large everything is, in percent. */
    scale: number
    /** Whether to look for updates. */
    checkUpdates: boolean
    /** Whether AI assistants may program the open project. */
    aiIntegration: boolean
    /** Where the MCP server listens, on 127.0.0.1. */
    aiPort: number
  }
  update: UpdateState
  /** Whether this build can be updated: whether it knows whose signature to check. */
  canUpdate: boolean
  /** Why shortcuts do not work, for those that do not. */
  shortcutProblems: [ShortcutAction, string][]
  ai: {
    /** Whether the MCP server runs. */
    running: boolean
    /** Whether a client has a session or asked something lately. */
    connected: boolean
    /** Why it does not run. */
    error: string | null
  }
}

/** Matches `UpdateView` in src-tauri/src/updates.rs. */
export type UpdateState =
  | { state: 'none' }
  | { state: 'available'; version: string; notes: string | null }
  /** From 0 to 1, if the size is known. */
  | { state: 'downloading'; progress: number | null }
  | { state: 'failed'; version: string; message: string }

export type Theme = 'dark' | 'lowLight'

export type ShortcutAction = 'blackout' | 'releaseAll' | 'outputEnabled'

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

/** The fixtures and groups of the show. Matches `RigView` in src-tauri/src/fixtures.rs. */
export interface Rig {
  /** In the order of the code. */
  fixtures: Fixture[]
  groups: Group[]
}

export interface Fixture {
  id: string
  name: string
  kind: string
  mode: string
  universe: number
  address: number
  /** The last channel. */
  end: number
  position: Vector
  tags: string[]
  /** Itself, followed by its cells. */
  parts: Part[]
  location: Location | null
}

/** A fixture or one of its cells. */
export interface Part {
  name: string
  attributes: Attribute[]
}

/** An attribute, and what it can be set to. Matches `AttributeView` in src-tauri/src/programmer.rs. */
export interface Attribute {
  name: string
  kind: 'number' | 'color' | 'strobe' | 'options'
  /** The lowest and the highest number. */
  range: [number, number]
  options: string[]
}

/** The value of an attribute. Matches `ValueView` there. */
export type AttributeValue = number | string | LightColor

export interface Group {
  name: string
  members: { name: string; /** The id of the fixture. */ fixture: string }[]
  location: Location | null
}

/** What there is to see in the visualizer. Matches `SceneView` in src-tauri/src/scene.rs. */
export interface Scene {
  /** Different for each version of the show. */
  id: number
  /** In the order of the code. */
  fixtures: SceneFixture[]
  /** What else is on the stage. */
  stage: StageElement[]
}

/** Matches `StageElement` in crates/iridian-core/src/stage.rs. */
export type StageElement = { name: string | null } & (
  | { type: 'floor'; /** The middle of its front edge. */ position: Vector; size: [number, number] }
  | {
      type: 'deck' | 'box'
      /** The middle of its bottom. */
      position: Vector
      rotation: Vector
      size: Vector
    }
  | {
      type: 'screen'
      /** Its middle. */
      position: Vector
      rotation: Vector
      size: [width: number, height: number]
    }
  | {
      type: 'model'
      file: string
      /** Where its origin is. */
      position: Vector
      rotation: Vector
      /** How many metres its unit is. */
      scale: number
      /** Which of its axes points up. */
      up: 'y' | 'z'
    }
  | { type: 'truss'; from: Vector; to: Vector; profile: TrussProfile }
)

/** A 3D model that is on the stage. Matches `ModelView` in src-tauri/src/models.rs. */
export interface StageModel {
  file: string
  /** Whether it is that of fixtures. Such a model is simpler. */
  fixture: boolean
  /** What to ask for it with. It is another one once the file has changed. `null` if it has not been loaded. */
  number: number | null
  /** Why it cannot be shown. */
  error: string | null
}

export type TrussProfile = 'box-30' | 'box-40' | 'triangle-30' | 'ladder-30' | 'pipe'

export type Shape =
  | 'par'
  | 'moving-head'
  | 'scanner'
  | 'bar'
  | 'strobe'
  | 'blinder'
  | 'hazer'
  | 'smoke'
  | 'dimmer'
  | 'other'

/** Metres are to the audience's right, up, and towards the audience. */
export type Vector = [x: number, y: number, z: number]

export interface SceneFixture {
  id: string
  name: string
  universe: number
  address: number
  shape: Shape
  /** Width, height and depth, in metres, if they are known. */
  dimensions: Vector | null
  /** The file with its 3D model, if it has one. */
  model: string | null
  position: Vector
  /** In degrees, around its own Y axis, then X, then Z. */
  rotation: Vector
  /** What it turns around, if it does. */
  pan: Axis | null
  /** Likewise. It turns along as the fixture pans. */
  tilt: Axis | null
  cells: {
    name: string
    /** From the fixture's position, before the fixture is rotated. */
    position: Vector
  }[]
  /** What makes light, in the order of frames: the positions of cells, or `null` for the fixture itself. */
  lights: (number | null)[]
  /** The names of its gobos and prisms. */
  gobos: string[]
  prisms: string[]
}

/** What a part of a fixture turns around, through the fixture's position. */
export interface Axis {
  /** Its direction, before the fixture is rotated. Turning is counterclockwise if it points at you. */
  direction: Vector
  /** How far it can turn from one end to the other, in degrees. */
  range: number
}

/** What a fixture has been told to do. */
export interface FixtureValues {
  /** As in CSS. Those of its cells, if they differ. */
  colors: string[]
  /** The least and the most of its cells, from 0 to 1. */
  dimmer: [number, number] | null
  others: [attribute: string, text: string][]
}

/** What is being played. Matches `PlaybackView` in src-tauri/src/playback.rs. */
export interface Playback {
  /** The tempo, in beats per minute. */
  bpm: number
  effects: Effect[]
  stacks: CueStack[]
  /** What is set by hand. */
  programmer: Programmed[]
  transport: Transport
}

export interface Transport {
  source: ClockSource
  timecode: string
  /** In seconds. */
  position: number
  playing: boolean
  /** How external timecode is doing. */
  signal: 'none' | 'present' | 'freewheel'
  /** The section that is played over and over, from and to, in seconds. */
  looped: [number, number] | null
}

export type ClockSource = 'internal' | 'audio' | 'mtc' | 'ltc' | 'artnet-tc'

export interface Programmed {
  /** The name of the fixture or cell. */
  part: string
  attribute: string
  value: AttributeValue
}

export interface Effect {
  name: string
  running: boolean
  /** How far it has faded in, from 0 to 1. */
  level: number
}

export interface CueStack {
  name: string
  cues: string[]
  current: string | null
  /** The cue that GO goes to, if any. */
  next: string | null
  /** How much of the last fade is over, from 0 to 1. */
  progress: number
}

/** What is on the timeline. Matches `TimelineView` in src-tauri/src/timeline.rs. All times are in seconds. */
export interface Timeline {
  events: TimelineEvent[]
  markers: Marker[]
  tempo: TempoMap
  tracks: Track[]
}

export interface TimelineEvent {
  time: number
  /** If it has one. */
  end: number | null
  timecode: string
  location: Location | null
}

export interface Marker {
  name: string
  time: number
  timecode: string
  location: Location | null
}

export interface TempoMap {
  changes: {
    time: number
    /** How many beats there have been by then. */
    beat: number
    bpm: number
  }[]
  beatsPerBar: number
}

export interface Track {
  file: string
  start: number
  location: Location | null
  /** If it is a song. */
  song: Song | null
}

/** What is known of a song from its analysis. Times are on the timeline, in seconds. */
export interface Song {
  /** The path of its analysis. */
  analysis: string
  /** Why there is no analysis, if there is none. */
  problem: string | null
  /** Whether the audio has changed since it was analysed. */
  stale: boolean
  /** What made the analysis. */
  provider: string | null
  bars: { bar: number; time: number }[]
  sections: {
    start: number
    end: number | null
    label: string
    kind: string | null
    confidence: number | null
  }[]
  /** How loud it is, from 0 to 1. */
  energy: { name: string; rate: number; values: number[] } | null
}

export interface Waveform {
  duration: number
  /** The highest of each part of the file, from 0 to 255. */
  peaks: number[]
}

/** Matches `PlaybackCommand` in crates/iridian-core/src/playback.rs. */
export type PlaybackCommand =
  | { type: 'startEffect' | 'stopEffect'; name: string }
  | { type: 'go' | 'back'; stack: string }
  | { type: 'goTo'; stack: string; cue: string }
  | { type: 'releaseStack'; stack: string; fade: number }
  | { type: 'transportPlay' | 'transportPause' }
  | { type: 'transportSeek'; to: number }
  | { type: 'transportLoop'; from: number; to: number }
  | { type: 'transportClearLoop' }

type CoreEvent =
  | { type: 'state'; data: CoreState }
  | { type: 'rig'; data: Rig }
  | { type: 'scene'; data: Scene }
  | { type: 'models'; data: StageModel[] }
  | { type: 'timeline'; data: Timeline }
  | { type: 'playback'; data: Playback }
  | { type: 'log'; data: LogRecord[] }

let state: CoreState | undefined
let rig: Rig = { fixtures: [], groups: [] }
let models: StageModel[] = []
let scene: Scene = { id: 0, fixtures: [], stage: [] }
let timeline: Timeline = {
  events: [],
  markers: [],
  tempo: { changes: [], beatsPerBar: 4 },
  tracks: [],
}
let playback: Playback = {
  bpm: 120,
  effects: [],
  stacks: [],
  programmer: [],
  transport: {
    source: 'internal',
    timecode: '00:00:00:00',
    position: 0,
    playing: false,
    signal: 'none',
    looped: null,
  },
}
let log: LogRecord[] = []
let selection: readonly string[] = []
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
      if (event.type === 'state') {
        // Those of another show have other fixtures.
        if (state?.project?.path !== event.data.project?.path) selection = []
        state = event.data
      } else if (event.type === 'rig') rig = event.data
      else if (event.type === 'scene') scene = event.data
      else if (event.type === 'models') models = event.data
      else if (event.type === 'timeline') timeline = event.data
      else if (event.type === 'playback') playback = event.data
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

/** The fixtures and groups of the show. */
export function useRig() {
  return useSyncExternalStore(subscribe, () => rig)
}

/**
 * The names of the fixtures and cells that are selected, for all panels. Some may be gone, but come back once the
 * code has them again.
 */
export function useSelection() {
  return useSyncExternalStore(subscribe, () => selection)
}

/** Selects some fixtures and cells, and no others. */
export function select(names: readonly string[]) {
  selection = [...new Set(names)]
  notify()
}

/** Selects them as well. */
export function selectMore(names: readonly string[]) {
  select([...selection, ...names])
}

/** Selects them as well, or no longer if all of them were. */
export function toggleSelected(names: readonly string[]) {
  const others = selection.filter((name) => !names.includes(name))
  select(names.every((name) => selection.includes(name)) ? others : [...others, ...names])
}

/** The channels of a fixture, such as `1.101–108`. */
export function patchText({
  universe,
  address,
  end,
}: Pick<Fixture, 'universe' | 'address' | 'end'>) {
  return `${universe}.${address}${end > address ? `–${end}` : ''}`
}

/** What there is to see in the visualizer. It is another object only if the code has been loaded. */
export function useScene() {
  return useSyncExternalStore(subscribe, () => scene)
}

/** The 3D models on the stage. */
export function useModels(): StageModel[] {
  return useSyncExternalStore(subscribe, () => models)
}

/** What is on the timeline. */
export function useTimeline() {
  return useSyncExternalStore(subscribe, () => timeline)
}

/** The waveform of a track. */
export function waveform(file: string) {
  return invoke<Waveform>('waveform', { file })
}

/** Part of what is being played. Parts stay the same object only until the next change of any part. */
export function usePlayback<T>(select: (playback: Playback) => T): T {
  return useSyncExternalStore(subscribe, () => select(playback))
}

/** The cue stack that was operated last. */
let lastStack: string | undefined

/** The one that shortcuts operate: the last one that was, or else the first. */
export function selectStack({ stacks }: Playback) {
  return stacks.find(({ name }) => name === lastStack) ?? stacks[0]
}

/** The cue stack that shortcuts operate. */
export function currentStack() {
  return selectStack(playback)
}

export function play(command: PlaybackCommand) {
  if ('stack' in command && command.stack !== lastStack) {
    lastStack = command.stack
    for (const listener of listeners) listener()
  }
  void invoke('play', { command })
}

/** Sets an attribute of fixtures and cells by hand. Without a value, that is taken back. */
export function program(parts: string[], attribute: string, value: AttributeValue | null) {
  void invoke('program', { parts, attribute, value })
}

/** Takes back everything that is set by hand. */
export function clearProgrammer() {
  void invoke('clear_programmer')
}

/** Code for what is set by hand on fixtures and cells, or on all if none are given. */
export function programmerCode(parts: string[]) {
  return invoke<string>('programmer_code', { parts })
}

/** What a fixture or cell is sent. */
export function partValues(part: string) {
  return invoke<Record<string, AttributeValue>>('part_values', { part })
}

/** The values of all fixtures, in the order of the code. */
export function fixtureValues() {
  return invoke<FixtureValues[]>('fixture_values')
}

/** What has been logged, oldest first. */
export function useLog() {
  return useSyncExternalStore(subscribe, () => log)
}

export function clearLog() {
  log = []
  notify()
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

/** Asks where a new project goes, makes it and opens it. */
export function newProject() {
  void invoke('new_project')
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

/** Fails if the keys cannot be used. */
export function setShortcut(action: ShortcutAction, keys: string | null) {
  return invoke<void>('set_shortcut', { action, keys })
}

/** Shortcuts do nothing while the user chooses other keys. */
export function chooseShortcut(choosing: boolean) {
  void invoke('choose_shortcut', { choosing })
}

export function setTheme(theme: Theme) {
  return invoke<void>('set_theme', { theme })
}

export function setScale(scale: number) {
  return invoke<void>('set_scale', { scale })
}

/** Fails if it cannot be installed, such as under Show Lock. */
export function installUpdate() {
  return invoke<void>('install_update')
}

export function dismissUpdate() {
  void invoke('dismiss_update')
}

export function setCheckUpdates(check: boolean) {
  return invoke<void>('set_check_updates', { check })
}

export function setAiIntegration(on: boolean) {
  return invoke<void>('set_ai_integration', { on })
}

export function setAiPort(port: number) {
  return invoke<void>('set_ai_port', { port })
}

/** Clients with the old token are no longer answered. */
export function newAiToken() {
  return invoke<void>('new_ai_token')
}

/** What to paste into AI clients, with the token. */
export function aiConfig() {
  return invoke<{ claudeCode: string; claudeDesktop: string }>('ai_config')
}

export function dismissRecovery() {
  void invoke('dismiss_recovery')
}

/** Restores the show that was open when Iridian ended, or only opens its project. */
export function restoreShow(show: boolean) {
  void invoke('restore', { show })
}

export function showCrashReport() {
  void invoke('show_crash_report')
}

/** Opens the page where it can be reported. */
export function reportCrash() {
  void invoke('report_crash')
}

/** Turns Show Lock on or off. Asks the user first if that loads changes. */
export function setLocked(locked: boolean) {
  void invoke('set_locked', { locked })
}

/** Has changes checked, and applied if they are fine. */
export function applyChanges() {
  void invoke('apply_changes')
}

/** A file that Show Lock has not applied the changes of. */
export interface FileChange {
  file: string
  /** Nothing if it is new. */
  before: string | null
  /** Nothing if it was deleted. */
  after: string | null
}

export function pendingChanges() {
  return invoke<FileChange[]>('pending_changes')
}

/** What there is in the copy of the Open Fixture Library. Matches `LibraryView` in src-tauri/src/library.rs. */
export interface Library {
  /** By manufacturer and name. */
  fixtures: LibraryFixture[]
  /** When it was downloaded, in milliseconds since 1970. `null` if it never was. */
  synced: number | null
}

export interface LibraryFixture {
  key: string
  manufacturer: string
  name: string
  categories: string[]
}

/** A fixture that could be added to the project. Matches `PreviewView` there. */
export interface FixturePreview {
  id: number
  name: string
  manufacturer: string
  /** What it is called in code. */
  export: string
  /** Where its code goes. */
  path: string
  /** Where its 3D model goes, if it has one. */
  model: string | null
  origin: string[]
  /** What could not be converted. */
  notes: string[]
  modes: { name: string; channels: FixtureChannel[] }[]
  /** Whether it is in the project already. */
  file: 'new' | 'same' | 'different'
  /** What is in the file and what would be, if these differ. */
  change: { before: string; after: string } | null
  /** Whether it would replace another 3D model. */
  replacesModel: boolean
}

export interface FixtureChannel {
  name: string
  /** What it controls, if that is known. */
  attribute: string | null
  /** Whether these are the lower 8 of 16 bits. */
  fine: boolean
  /** From 1, if it is for one only. */
  cell: number | null
}

export function library() {
  return invoke<Library>('library')
}

/** Downloads the Open Fixture Library. */
export function syncLibrary() {
  return invoke<Library>('sync_library')
}

export function previewLibraryFixture(key: string) {
  return invoke<FixturePreview>('preview_library_fixture', { key })
}

/** Asks the user for a file. `null` if they do not choose one. */
export function chooseFixtureFile() {
  return invoke<FixturePreview | null>('choose_fixture_file')
}

export async function previewFixtureFile(file: File) {
  // All that counts of its name, which can have letters that are not allowed here.
  const extension = /\.([a-z]+)$/i.exec(file.name)?.[1] ?? ''
  const content = new Uint8Array(await file.arrayBuffer())
  return invoke<FixturePreview>('preview_fixture_file', content, { headers: { extension } })
}

/** Adds a fixture to the project. If somebody else has changed the file, nothing is written. */
export function addFixture(id: number) {
  return invoke<{ conflict: boolean; preview: FixturePreview }>('add_fixture', { id })
}

/** Stops all effects, releases all cue stacks, and clears the programmer. */
export function releaseAll() {
  void invoke('release_all')
}

export function setBlackout(on: boolean) {
  void invoke('set_blackout', { on })
}

/** Enables or disables all outputs at once. */
export function setOutputsEnabled(enabled: boolean) {
  void invoke('set_outputs_enabled', { enabled })
}

/** How the analysis of a song is going. */
export interface AnalysisProgress {
  /** The song, from the project. */
  file: string
  stage: string
  /** From 0 to 1, if it is known. */
  progress: number | null
  /** Once it is over. */
  outcome: 'done' | 'failed' | 'stopped' | null
  error: string | null
}

/**
 * Analyses a song of the project and writes its analysis next to it. The app asks the user first if
 * there is one already. Resolves to the path of the analysis.
 */
export function analyseAudio(file: string) {
  return invoke<string>('analyse_audio', { file })
}

export function stopAnalysis(file: string) {
  return invoke<void>('stop_analysis', { file })
}

/** Is told how analyses go, until it is unlistened. */
export function onAnalysis(listener: (progress: AnalysisProgress) => void): Promise<UnlistenFn> {
  return listen<AnalysisProgress>('analysis', (event) => listener(event.payload))
}
