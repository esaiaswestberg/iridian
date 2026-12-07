import { bridge, checkNumber, type ClockSource, insideIridian } from './bridge'
import { now } from './callback'
import { isLoading, onFrame } from './frame'
import { play } from './playback'
import { recording } from './recording'
import { type Signal, State } from './signal'

export type { ClockSource } from './bridge'

/** Frames per second of timecode. `'29.97df'` is drop-frame. */
export type FrameRate = 24 | 25 | '29.97df' | 30

/** A point in time: in seconds, or timecode such as `'00:01:30:00'`. */
export type TimeInput = number | string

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
}

const SOURCES: readonly ClockSource[] = ['internal', 'audio', 'mtc', 'ltc', 'artnet-tc']
const FRAME_RATES: readonly FrameRate[] = [24, 25, '29.97df', 30]
const LONGEST_FREEWHEEL = 3600

class OwnTransport implements Transport {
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
    if (isLoading()) this.#declare()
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
    this.#declare()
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
    if (isLoading()) this.#declare()
  }

  #declare(): void {
    bridge().declareTransport({
      source: this.#source,
      frameRate: `${this.#frameRate}`,
      freewheel: this.#freewheel,
    })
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
    this.#warn('seek')
    play({ type: 'transportSeek', to, initial: isInitial() })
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

const isInitial = () => isLoading() && !recording()

const isExternal = (source: ClockSource) =>
  source === 'mtc' || source === 'ltc' || source === 'artnet-tc'

/** Throws unless it is a time. */
export function checkTime(time: unknown, rate?: FrameRate): asserts time is TimeInput {
  if (typeof time === 'number' && Number.isFinite(time)) return
  if (typeof time !== 'string') {
    throw new TypeError(
      `A time must be in seconds or like '00:01:30:00', not ${bridge().inspect(time)}`,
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
