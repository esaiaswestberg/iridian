import './timer'

export {
  type Attribute,
  type AttributeName,
  type Attributes,
  type FrameContext,
  type GoboInput,
  type ReleaseOptions,
  type SetOptions,
  type StrobeValue,
} from './attribute'
export { audio, type Audio, type AudioBands, type AudioEvent } from './audio'
export {
  color,
  hsv,
  kelvin,
  mix,
  rgb,
  type Color,
  type ColorInput,
  type ColorName,
  type EmitterLevels,
} from './color'
export {
  type Button,
  type ColorPicker,
  type Control,
  type Encoder,
  type Fader,
  type Pressable,
  type Select,
  type TriggerButton,
  type XY,
  type XYValue,
} from './control'
export {
  cue,
  cueStack,
  type Cue,
  type CueOptions,
  type CueStack,
  type CueStackOptions,
} from './cue'
export {
  defineFixture,
  type AttributePath,
  type CellLayout,
  type ChannelRange,
  type ChannelSpec,
  type Emitter,
  type EmitterName,
  type FixtureDefinition,
  type ModeOf,
  type Physical,
  type Shape,
  type WheelSlot,
} from './definition'
export {
  effect,
  releaseAll,
  type Effect,
  type EffectAttributes,
  type EffectOptions,
  type EffectTarget,
} from './effect'
export {
  fixture,
  type AnyFixture,
  type Cell,
  type Fixture,
  type FixtureOptions,
  type PatchOptions,
  type PlaceOptions,
  type WhiteStrategy,
} from './fixture'
export {
  gen,
  noise,
  ramp,
  random,
  saw,
  sine,
  square,
  steps,
  triangle,
  type Generator,
  type GeneratorContext,
  type GeneratorOptions,
  type SquareOptions,
  type WaveOptions,
} from './generator'
export { group, type FixtureSet, type Group, type GroupAttribute } from './group'
export { layer, type Blend, type Layer, type LayerOptions } from './layer'
export {
  midi,
  type MidiDevice,
  type MidiFeedback,
  type MidiMessage,
  type MidiNote,
  type MidiSend,
  type MidiValue,
  type RelativeFormat,
} from './midi'
export {
  osc,
  type Osc,
  type OscBindOptions,
  type OscFloat,
  type OscMessage,
  type OscSignal,
  type OscValue,
} from './osc'
export { output, type OutputControl } from './output'
export { type NumberInput } from './parameter'
export { select, type Query } from './select'
export { computed, onChange, signal, type Signal, type WritableSignal } from './signal'
export {
  surface,
  type ButtonOptions,
  type CueStackControlOptions,
  type ColorPickerOptions,
  type ControlOptions,
  type EncoderOptions,
  type FaderOptions,
  type Placement,
  type SelectOptions,
  type Surface,
  type SurfaceOptions,
  type TriggerButtonOptions,
  type XYOptions,
} from './surface'
export { tempo, type Beat, type LinkTempo, type Tempo, type TempoSource } from './tempo'
export {
  bar,
  type Hits,
  section,
  type SectionKind,
  song,
  type Song,
  type SongSection,
  type SongTimeInput,
} from './song'
export { track, type Track, type TrackOptions } from './track'
export {
  transport,
  type BarTime,
  type ClockSource,
  type FrameRate,
  type Marker,
  type SectionTime,
  type SongTime,
  type TempoChange,
  type TimeInput,
  type Transport,
} from './transport'
export { at, type AtOptions, between } from './timeline'
export { universe, type RawChannel, type Universe } from './universe'
export { type Vector, type VectorInput } from './vector'

// What scripts can use without importing it, on top of the language itself.
declare global {
  /** Writes to Iridian's Log panel. */
  interface Console {
    debug(...values: unknown[]): void
    log(...values: unknown[]): void
    info(...values: unknown[]): void
    warn(...values: unknown[]): void
    error(...values: unknown[]): void
    trace(...values: unknown[]): void
    /** Writes an error if the condition is false. */
    assert(condition?: boolean, ...values: unknown[]): void
  }

  var console: Console

  /**
   * Calls a function after some time, in milliseconds. It is called between two frames, so it can be
   * up to a frame late. Saving stops all timers.
   *
   * Returns a number to stop it with.
   */
  function setTimeout(callback: () => unknown, delay?: number): number
  /** Calls a function again and again, with some time in between, in milliseconds. */
  function setInterval(callback: () => unknown, delay?: number): number
  function clearTimeout(id: number | null | undefined): void
  function clearInterval(id: number | null | undefined): void
}
