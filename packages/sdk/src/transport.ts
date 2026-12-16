import {
  bridge,
  checkNumber,
  type ClockSource,
  insideIridian,
  type TransportConfig,
} from './bridge'
import { now } from './callback'
import { isLoading, onFrame } from './frame'
import { play } from './playback'
import { recording } from './recording'
import { type Signal, State } from './signal'

export type { ClockSource } from './bridge'

/** Frames per second of timecode. `'29.97df'` is drop-frame. */
export type FrameRate = 24 | 25 | '29.97df' | 30

/** A beat of a bar, if there is a tempo map. Both count from 1. */
export interface BarTime {
  readonly bar: number
  /** Defaults to 1. */
  readonly beat?: number | undefined
}

/** A point in time that has a name. */
export interface Marker {
  /** Its name. */
  readonly marker: string
}

/**
 * The start of a section of a song, such as `section('chorus', 2)`, for that song's `at()` and
 * `between()`. Its `end` is where the section ends.
 */
export interface SectionTime {
  /** Its name, or its kind, such as `'chorus'`. */
  readonly section: string
  /** Which of them, from 1. */
  readonly nth: number
  /** Whether it is the end of the section. */
  readonly end?: boolean | undefined
}

/** A point in a song, wherever it is on the timeline: made by `song.bar()`, `song.section()` or `song.time()`. */
export type SongTime = { readonly song: string } & (
  | { readonly at: number }
  | BarTime
  | (Omit<SectionTime, 'end'> & { readonly end?: boolean | undefined })
)

/**
 * A point in time: in seconds, timecode such as `'00:01:30:00'`, a bar of the tempo map such as
 * `{ bar: 17 }`, a marker, or a point in a song.
 */
export type TimeInput = number | string | BarTime | Marker | SongTime | SectionTime

/** The tempo from a point on. */
export interface TempoChange {
  readonly at: TimeInput
  /** In beats per minute. */
  readonly bpm: number
}

/** Where the show is in time. Iridian keeps it, so it carries on when the code changes. */
export interface Transport {
  /**
   * Where the time comes from. Defaults to `'internal'`.
   *
   * With timecode (`'mtc'`, `'ltc'` or `'artnet-tc'`), the transport goes wherever that says.
   */
  source: ClockSource
  /** Which timecode is used. Can only be set while the code loads. Defaults to 25. */
  frameRate: FrameRate
  /** How long it carries on when timecode drops out, in seconds. Then it holds. Defaults to 1. */
  freewheel: number
  /**
   * All markers, by their names. They can be used before they are made.
   *
   * ```ts
   * at(transport.markers.chorus, () => song.go())
   * ```
   */
  readonly markers: Readonly<Record<string, Marker>>
  /** In seconds. */
  readonly position: Signal<number>
  /** Such as `'00:01:30:00'`. */
  readonly timecode: Signal<string>
  readonly playing: Signal<boolean>
  /**
   * Goes on from where it is.
   *
   * If the code does this while it loads, it only counts when the project has just been opened, so
   * that saving does not change where the show is. The same goes for `pause` and `seek`.
   */
  play(): void
  pause(): void
  /** Goes somewhere else. */
  seek(to: TimeInput): void
  /** Gives a name to a point in time. */
  marker(name: string, time: TimeInput): Marker
  /**
   * Says what the tempo is on the timeline:
   *
   * ```ts
   * transport.tempoMap([{ at: 0, bpm: 128 }, { at: '00:02:10:00', bpm: 140 }])
   * ```
   *
   * The first bar starts at the first tempo. `tempo.source = 'timeline'` has everything else follow it.
   */
  tempoMap(map: readonly TempoChange[]): void
}

const SOURCES: readonly ClockSource[] = ['internal', 'audio', 'mtc', 'ltc', 'artnet-tc']
const FRAME_RATES: readonly FrameRate[] = [24, 25, '29.97df', 30]
const LONGEST_FREEWHEEL = 3600

// As in crates/iridian-engine/src/tempo.rs.
const SLOWEST = 1
const FASTEST = 999

const config: TransportConfig = {
  source: 'internal',
  frameRate: '25',
  freewheel: 1,
  tempoSource: 'manual',
  beatsPerBar: 4,
  midiClockDevice: null,
  linkQuantum: null,
}

/** Says something about the transport or the tempo while the code loads. */
export function declareTransport(changes: Partial<TransportConfig>): void {
  Object.assign(config, changes)
  bridge().declareTransport(config)
}

/** The names of all markers. */
const markers = new Set<string>()

class OwnTransport implements Transport {
  readonly markers = new Proxy<Record<string, Marker>>(
    {},
    { get: (_, name) => ({ marker: String(name) }) },
  )
  readonly position = new State(now().transport.position)
  readonly timecode = new State(now().transport.timecode)
  readonly playing = new State(now().transport.playing)
  #source: ClockSource = 'internal'
  #frameRate: FrameRate = 25
  #freewheel = 1
  /** The number of the last command that changes the source. */
  #told = 0

  constructor() {
    if (insideIridian) onFrame(() => this.#update())
  }

  get source(): ClockSource {
    return this.#source
  }

  set source(source: ClockSource) {
    if (!SOURCES.includes(source)) {
      const list = SOURCES.map((source) => `'${source}'`).join(', ')
      throw new TypeError(
        `The source of the transport must be one of ${list}, not ${bridge().inspect(source)}`,
      )
    }
    if (recording() || !isLoading()) {
      const told = play({ type: 'transportSource', source })
      if (recording()) return
      this.#told = told
    }
    this.#source = source
    if (isLoading()) declareTransport({ source })
  }

  get frameRate(): FrameRate {
    return this.#frameRate
  }

  set frameRate(rate: FrameRate) {
    if (!FRAME_RATES.includes(rate)) {
      throw new TypeError(
        `The frame rate of the transport must be 24, 25, '29.97df' or 30, not ${bridge().inspect(rate)}`,
      )
    }
    if (!isLoading() || recording()) {
      throw new Error('The frame rate of the transport can only be set while the code loads')
    }
    this.#frameRate = rate
    declareTransport({ frameRate: `${rate}` })
  }

  get freewheel(): number {
    return this.#freewheel
  }

  set freewheel(seconds: number) {
    checkNumber(seconds, 'transport.freewheel')
    const clamped = Math.min(Math.max(seconds, 0), LONGEST_FREEWHEEL)
    if (recording() || !isLoading()) play({ type: 'transportFreewheel', seconds: clamped })
    if (recording()) return
    this.#freewheel = clamped
    if (isLoading()) declareTransport({ freewheel: clamped })
  }

  play(): void {
    this.#warn('play')
    play({ type: 'transportPlay', initial: isInitial() })
  }

  pause(): void {
    this.#warn('pause')
    play({ type: 'transportPause', initial: isInitial() })
  }

  seek(to: TimeInput): void {
    checkTime(to, this.#frameRate)
    if (typeof to === 'object' && 'marker' in to && !isLoading() && !markers.has(to.marker)) {
      throw new Error(`There is no marker '${to.marker}'`)
    }
    this.#warn('seek')
    play({ type: 'transportSeek', to, initial: isInitial() })
  }

  marker(name: string, time: TimeInput): Marker {
    if (typeof name !== 'string' || name === '') {
      throw new TypeError(`A marker's name must be a string, not ${bridge().inspect(name)}`)
    }
    checkTime(time)
    checkLoading('Markers')
    bridge().declareMarker(name, time)
    markers.add(name)
    return { marker: name }
  }

  tempoMap(map: readonly TempoChange[]): void {
    if (!Array.isArray(map)) {
      throw new TypeError(
        `A tempo map is a list such as [{ at: 0, bpm: 120 }], not ${bridge().inspect(map)}`,
      )
    }
    checkLoading('The tempo map')
    for (const { at, bpm } of map as readonly TempoChange[]) {
      checkTime(at)
      checkNumber(bpm, 'A tempo')
      if (bpm < SLOWEST || bpm > FASTEST) {
        throw new RangeError(`A tempo must be from ${SLOWEST} to ${FASTEST}, not ${bpm}`)
      }
    }
    bridge().declareTempoMap(map)
  }

  /** Says so if something will not do anything. */
  #warn(what: string): void {
    if (recording() || isLoading() || !isExternal(this.#source)) return
    console.warn(`The transport follows ${this.#source}, so ${what}() does nothing`)
  }

  #update(): void {
    const { applied, transport } = now()
    this.position.put(transport.position)
    this.timecode.put(transport.timecode)
    this.playing.put(transport.playing)
    // Until then, what the code has said is not in there.
    if (applied >= this.#told) this.#source = transport.source
  }
}

/** Throws unless the code loads. */
export function checkLoading(what: string): void {
  if (!isLoading() || recording()) throw new Error(`${what} can only be set while the code loads`)
}

const isInitial = () => isLoading() && !recording()

const isExternal = (source: ClockSource) =>
  source === 'mtc' || source === 'ltc' || source === 'artnet-tc'

/** Throws unless it is a time. */
export function checkTime(time: unknown, rate?: FrameRate): asserts time is TimeInput {
  if (typeof time === 'number' && Number.isFinite(time)) return
  if (typeof time === 'object' && time !== null) {
    if ('song' in time && typeof time.song !== 'string') {
      throw new TypeError(`A point in a song needs its path, not ${bridge().inspect(time.song)}`)
    }
    if ('marker' in time && typeof time.marker === 'string') return
    if ('bar' in time && Number.isFinite(time.bar)) {
      if (!('beat' in time) || time.beat === undefined || Number.isFinite(time.beat)) return
    }
    if ('section' in time && typeof time.section === 'string') {
      const { nth } = time as { nth?: unknown }
      if (nth === undefined || (Number.isInteger(nth) && (nth as number) >= 1)) return
    }
    if ('song' in time && 'at' in time && Number.isFinite(time.at)) return
  }
  if (typeof time !== 'string') {
    throw new TypeError(
      `A time must be in seconds, like '00:01:30:00', like { bar: 17 }, a marker or a point in a song, not ${bridge().inspect(time)}`,
    )
  }
  const match = /^(\d{1,2}):(\d{1,2}):(\d{1,2})[:;.](\d{1,2})$/.exec(time)
  if (!match) throw new TypeError(`'${time}' is not a timecode like '00:01:30:00'`)
  // Otherwise, Iridian checks the rest when the frame rate is known.
  if (rate === undefined) return
  const [hours = 0, minutes = 0, seconds = 0, frames = 0] = match.slice(1).map(Number)
  const base = rate === '29.97df' ? 30 : rate
  const dropped = rate === '29.97df' && frames < 2 && seconds === 0 && minutes % 10 !== 0
  if (hours > 23 || minutes > 59 || seconds > 59 || frames >= base || dropped) {
    throw new TypeError(`There is no timecode '${time}' at ${rate} frames per second`)
  }
}

/** Where the show is in time. */
export const transport: Transport = new OwnTransport()
