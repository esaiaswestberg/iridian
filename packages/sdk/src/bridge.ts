/**
 * The connection to Iridian, which is written in Rust. Nothing here is part of the public API.
 *
 * The other half is in crates/iridian-script: `bootstrap.js` provides the functions and `ops.rs`
 * implements them.
 */

import type { StageElement } from './stage'

/** Matches `FixturePatch` in crates/iridian-core/src/show.rs. */
export interface FixturePatch {
  name: string
  universe: number
  address: number
  mode: string
  position: [number, number, number]
  rotation: [number, number, number]
  tags: readonly string[]
  options: {
    white?: string
    invertPan?: boolean
    invertTilt?: boolean
  }
}

export type Target =
  | { type: 'attribute'; owner: Owner; fixture: string; cell?: number; attribute: string }
  | { type: 'parameter'; number: number; what: string; attribute?: string }
  | { type: 'fixtureChannel'; fixture: string; channel: number }
  | { type: 'universeChannel'; universe: number; channel: number }

/** What sets an attribute. Matches `Owner` in crates/iridian-core/src/show.rs. */
export type Owner =
  | { type: 'layer'; name: string }
  | { type: 'effect'; name: string }
  | { type: 'cue'; stack: string; cue: string }

/** Matches `GeneratorSpec` in crates/iridian-script/src/generators.rs. */
export interface GeneratorSpec {
  attribute: string
  shape:
    | { type: 'wave'; wave: WaveName; duty: NumberSpec; from: OperandSpec; to: OperandSpec }
    | { type: 'steps'; steps: readonly OperandSpec[] }
  clock: {
    rate:
      | { type: 'beats'; beats: NumberSpec }
      | { type: 'tempo'; bpm: NumberSpec; beats: NumberSpec }
      | { type: 'hertz'; hertz: NumberSpec }
    /** How often that is in a cycle. */
    divide: number
  }
  phase: readonly PhaseSpec[]
  scale: readonly (readonly [NumberSpec, NumberSpec])[]
  /** Identifies it, if its speed can change. */
  key: string
}

export type WaveName = 'sine' | 'square' | 'saw' | 'ramp' | 'triangle' | 'random' | 'noise'

export type PhaseSpec =
  { type: 'fan'; amount: NumberSpec } | { type: 'offset'; by: NumberSpec } | { type: 'reverse' }

/** A number, or the number of a parameter. */
export type NumberSpec = number | { parameter: number }

/** The value of an attribute, or the number of a parameter that has one. */
export type OperandSpec =
  | { parameter: number }
  | { a: number; b?: number }
  | { color: readonly [number, number, number]; emitters: (readonly [number, number])[] }

/** Matches `LayerDeclaration` in crates/iridian-core/src/layer.rs. */
export interface LayerDeclaration {
  name: string
  priority: number
  blend: string | null
  attributes: readonly string[] | null
  /** The number of a parameter. */
  level: number
}

/** Matches `Command` in crates/iridian-core/src/show.rs. */
export type Command =
  | { type: 'blackout'; on: boolean }
  | { type: 'playback'; seq: number; command: PlaybackCommand }
  /** Sends a message to a MIDI device, by its number. */
  | { type: 'midi'; device: number; data: readonly number[] }
  | { type: 'osc'; to: string; address: string; args: readonly OscArg[] }

/** Matches `PlaybackCommand` in crates/iridian-core/src/playback.rs. */
export type PlaybackCommand =
  | { type: 'bpm'; bpm: number }
  | { type: 'tap'; at: number }
  | { type: 'startEffect'; name: string; initial: boolean }
  | { type: 'stopEffect'; name: string }
  | { type: 'toggleEffect'; name: string }
  | { type: 'releaseAll'; fade: number }
  | { type: 'go'; stack: string; initial: boolean }
  | { type: 'back'; stack: string }
  | { type: 'goTo'; stack: string; cue: string; initial: boolean }
  | { type: 'releaseStack'; stack: string; fade: number }
  | { type: 'transportPlay' | 'transportPause'; initial: boolean }
  | { type: 'tempoSource'; source: TempoSource }
  | { type: 'transportSeek'; to: TimeSpec; initial: boolean }
  | { type: 'transportSource'; source: ClockSource }
  | { type: 'transportFreewheel'; seconds: number }

/** Matches `ClockSource` in crates/iridian-core/src/transport.rs. */
export type ClockSource = 'internal' | 'audio' | 'mtc' | 'ltc' | 'artnet-tc'

/** Matches `TempoSource` in crates/iridian-core/src/transport.rs. */
export type TempoSource = 'manual' | 'timeline' | 'midi-clock' | 'link' | 'audio'

/** Matches `TimeInput` in crates/iridian-core/src/transport.rs. */
export type TimeSpec =
  | number
  | string
  | { readonly bar: number; readonly beat?: number | undefined }
  | { readonly marker: string }
  | {
      readonly section: string
      readonly nth?: number | undefined
      readonly end?: boolean | undefined
    }
  | ({ readonly song: string } & (
      | { readonly at: number }
      | { readonly bar: number; readonly beat?: number | undefined }
      | {
          readonly section: string
          readonly nth?: number | undefined
          readonly end?: boolean | undefined
        }
    ))

/** Matches `SongInfo` in crates/iridian-script/src/ops.rs. */
export interface SongInfo {
  /** In seconds, if it is known. */
  readonly duration: number | null
  readonly sections: readonly {
    /** In seconds from the start of the song. */
    readonly start: number
    readonly end: number | null
    readonly kind: string | null
    readonly name: string | null
    readonly label: string
    readonly confidence: number | null
  }[]
  /** Values per second. */
  readonly levelRate: number
  /** From 0 to 1, by name. */
  readonly levels: Readonly<Record<string, readonly number[]>>
  /** In seconds from the start of the song, by name. */
  readonly hits: Readonly<Record<string, readonly number[]>>
}

/** Matches `TransportConfig` in crates/iridian-core/src/transport.rs. */
export interface TransportConfig {
  source: ClockSource
  frameRate: '24' | '25' | '29.97df' | '30'
  /** In seconds. */
  freewheel: number
  tempoSource: TempoSource
  beatsPerBar: number
  midiClockDevice: string | null
  /** A bar if it is `null`. */
  linkQuantum: number | null
}

/** Matches `MomentInfo` in crates/iridian-script/src/ops.rs. */
export interface Moment {
  readonly time: number
  readonly beat: number
  readonly bpm: number
  readonly tempoSource: TempoSource
  /** How many other apps there are that use Ableton Link. */
  readonly linkPeers: number
  /** The last tempo that was in its parameter. */
  readonly declaredBpm: number | null
  /** The last playback command that Iridian has followed. */
  readonly applied: number
  readonly effects: readonly {
    readonly name: string
    readonly running: boolean
    /** Whether it is running or fading out. */
    readonly active: boolean
    /** Where it is, at its own speed. */
    readonly time: number
    readonly beat: number
  }[]
  readonly stacks: readonly {
    readonly name: string
    /** The name of the cue it is at, if any. */
    readonly current: string | null
    /** The names of cues whose values are used, or may be soon. */
    readonly used: readonly string[]
    /** How many times it has gone to a cue. */
    readonly steps: number
    /** The names of the last cues it has gone to, up to now. */
    readonly recent: readonly string[]
  }[]
  readonly transport: {
    readonly source: ClockSource
    /** In seconds. */
    readonly position: number
    readonly timecode: string
    readonly playing: boolean
    /** How external timecode is doing. */
    readonly signal: 'none' | 'present' | 'freewheel'
    /** How many events there have been that the code has something to do for. */
    readonly fired: number
    /** The names of the last of them, up to now. */
    readonly recent: readonly string[]
    /** Where each track starts, in seconds. */
    readonly tracks: readonly { readonly file: string; readonly start: number }[]
  }
}

/** Matches `EffectDeclaration` in crates/iridian-core/src/show.rs. */
export interface EffectDeclaration {
  name: string
  layer: string
  fadeIn: number
  fadeOut: number
  /** The numbers of parameters. */
  size: number
  speed: number
  bpm: number
  keep: boolean
  /** Whether it is a part of the timeline. */
  hidden?: boolean
}

/** Matches `EventDeclaration` in crates/iridian-core/src/timeline.rs. */
export interface EventDeclaration {
  name: string
  time: TimeSpec
  end: TimeSpec | null
  chase: boolean
}

/** Matches `EventActions` in crates/iridian-core/src/timeline.rs. */
export interface EventActions {
  commands: readonly PlaybackCommand[]
  endCommands: readonly PlaybackCommand[]
  callsCode: boolean
  onlyCode: boolean
  effects: readonly string[]
}

/** Matches `CueTiming` in crates/iridian-core/src/show.rs. */
export interface CueTiming {
  name: string
  fade: number
  fades: Readonly<Record<string, number>>
  delay: number
  follow: { after: number } | 'beat' | null
  release: boolean
}

/** Matches `OscArg` in crates/iridian-core/src/show.rs. */
export type OscArg =
  | { type: 'int'; value: number }
  | { type: 'float'; value: number }
  | { type: 'text'; value: string }
  | { type: 'bool'; value: boolean }

/** Matches `ControlDeclaration` in crates/iridian-core/src/control.rs. */
export interface ControlDeclaration {
  /** Its number. */
  surface: number
  id: string
  label: string
  at: [number, number]
  size: [number, number]
  key: string | null
  persist: boolean
  kind: ControlKind
}

export type ControlKind =
  | { type: 'label' }
  | {
      type: 'fader'
      range: readonly [number, number]
      default: number
      unit: string | null
      step: number | null
    }
  | {
      type: 'encoder'
      range: readonly [number, number] | null
      default: number
      unit: string | null
      step: number
    }
  | { type: 'button'; mode: 'flash' | 'toggle' | 'trigger'; default: boolean }
  | {
      type: 'xy'
      x: readonly [number, number]
      y: readonly [number, number]
      default: Point
    }
  | { type: 'colorPicker'; default: LightColor }
  | { type: 'select'; options: readonly string[]; default: string }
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

/** Matches `ControlValue` in crates/iridian-core/src/control.rs. */
export type ControlValue = number | boolean | string | Point | LightColor

/** Matches `Input` in crates/iridian-script/src/input.rs. */
export type Input =
  | { type: 'control'; control: number; input: ControlInput }
  | {
      type: 'midi'
      /** Its number. */
      device: number
      data: readonly number[]
      /** Whether this is only about the state that it is in, and not something new. */
      again: boolean
    }
  | { type: 'midiConnected'; device: number; connected: boolean }
  | {
      type: 'osc'
      address: string
      args: readonly (number | string | boolean | null)[]
      /** Where it is from, and where answers go. */
      from: string
      again: boolean
    }

export type ControlInput =
  { type: 'set'; value: ControlValue } | { type: 'press'; pressed: boolean }

export interface Bridge {
  /** Throws if it is not valid. Returns a number that stands for the definition. */
  defineFixture(json: string): number
  declareFixture(id: string, definition: number, patch: FixturePatch): void
  /** Returns a number that stands for the group. */
  declareGroup(name: string): number
  addToGroup(group: number, fixture: string): void
  declareLayer(layer: LayerDeclaration): void
  declareEffect(effect: EffectDeclaration): void
  /** Returns a number that stands for the stack. */
  declareCueStack(stack: { name: string; layer: string; tracking: boolean }): number
  /** Adds a cue to a stack. It releases some targets, and does something on GO. */
  addCue(
    stack: number,
    timing: CueTiming,
    releases: readonly number[],
    actions: readonly PlaybackCommand[],
  ): void
  /** Returns a number that stands for the event. */
  declareEvent(event: EventDeclaration): number
  setEvent(event: number, actions: EventActions): void
  declareStage(element: StageElement): void
  declareTrack(track: { file: string; start: TimeSpec; output: string | null }): void
  /** Like `declareTrack`, and returns the analysis of the song, if there is one. */
  declareSong(track: { file: string; start: TimeSpec; output: string | null }): SongInfo | null
  declareMarker(name: string, time: TimeSpec): void
  declareTempoMap(map: readonly { at: TimeSpec; bpm: number }[]): void
  declareTransport(transport: TransportConfig): void
  /** Returns a number that stands for the surface. */
  declareSurface(name: string, columns: number, rows: number, color: string | null): number
  /** Returns a number that stands for the control. */
  declareControl(control: ControlDeclaration): number
  /** The value that a control has at first. */
  controlValue(control: number): ControlValue | undefined
  setControl(control: number, value: ControlValue): void
  /** Returns a number that stands for the device, and what is known of it. */
  declareMidi(name: string): {
    number: number
    connected: boolean
    messages: readonly (readonly number[])[]
  }
  /**
   * Says that messages to an address are wanted, or to any. Returns the last one to that address, if
   * any.
   */
  declareOsc(
    address: string | null,
  ): { args: readonly (number | string | boolean | null)[]; from: string } | null
  /** What there is to hear right now. From then on, Iridian listens. */
  hearAudio(): { level: number; bands: readonly number[]; onsets: number; bpm: number }
  /** What has happened since the last time. */
  takeInputs(): Input[]
  /** Returns a number that stands for the target. */
  target(target: Target): number
  /** Returns a number that stands for what sets attributes. */
  owner(owner: Owner): number
  /** Like `target`, but faster, for an attribute. `cell` is -1 if it is one of the whole fixture. */
  attributeTarget(owner: number, fixture: string, cell: number, attribute: string): number
  /**
   * Has everything that a function declares be from the place in the project that called this. That
   * is a lot faster if there is a lot of it. The function must not call the project's code.
   */
  fromHere(run: () => void): void
  /** What the numbers mean depends on the target. */
  setValue(target: number, a: number, b?: number): void
  setColor(target: number, red: number, green: number, blue: number): void
  /** Adds the level of an emitter to a colour that has just been set. */
  setEmitter(target: number, emitter: number, level: number): void
  /** Returns a number that stands for a `GeneratorSpec`. */
  generator(json: string): number
  /** Sets a target to a generator, with its place among all that are. */
  setGenerator(target: number, generator: number, index: number, count: number): void
  /** Says that nothing sets a target any more, from a time on. Both times are in seconds. */
  release(target: number, at: number, fade: number): void
  /** The value that a target was last sent with, as numbers. Empty if it has none. */
  output(target: number): number[]
  /** Has a function called in every frame. See `runFrame` in frame.ts. */
  onFrame(callback: (time: number, stopped: number, loading: boolean) => void): void
  /** Says that a target is now set by a function. */
  setFunction(target: number): void
  /** Returns a number that stands for a function that is called when something happens. */
  callback(what: string): number
  /** Says that a callback is no longer needed. */
  forget(callback: number): void
  /** Says that the function of a target or a callback is about to be called, or -1 for neither. */
  begin(number: number): void
  /** Reports an error that the function of a target or a callback has thrown. */
  functionFailed(number: number, error: unknown): void
  /** The time of the frame that is being computed. */
  now(): Moment
  /** Has an effect once the show has loaded successfully. */
  command(command: Command): void
  /** Describes a value, for error messages. */
  inspect(value: unknown): string
}

// Iridian removes this before it runs the project's code.
const iridian = (globalThis as { __iridian?: Bridge }).__iridian

/** Whether this is running in Iridian, and not in a tool that only reads definitions. */
export const insideIridian = iridian !== undefined

export function bridge(): Bridge {
  if (!iridian) throw new Error('@iridian-dmx/sdk only works inside Iridian')
  return iridian
}

/** Throws unless the value is a number. Infinity is fine, as values are clamped anyway. */
export function checkNumber(value: unknown, what: string): asserts value is number {
  if (typeof value !== 'number' || Number.isNaN(value)) {
    throw new TypeError(`${what} must be a number, not ${bridge().inspect(value)}`)
  }
}

/** Throws unless the value is a whole number in the range. */
export function checkInteger(value: unknown, what: string, min: number, max: number): void {
  if (!Number.isInteger(value) || (value as number) < min || (value as number) > max) {
    throw new RangeError(
      `${what} must be a whole number from ${min} to ${max}, not ${bridge().inspect(value)}`,
    )
  }
}

export function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max)
}
