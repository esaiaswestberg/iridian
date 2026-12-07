import { bridge, checkInteger } from './bridge'
import { Callback } from './callback'
import { onFrame } from './frame'
import { later } from './input'
import { type Signal, State } from './signal'

/** Parts of the spectrum, each from 0, which is 60 dB below the loudest, to 1. */
export interface AudioBands {
  /** Up to 250 Hz. */
  readonly low: Signal<number>
  /** From 250 Hz to 4 kHz. */
  readonly mid: Signal<number>
  /** From 4 kHz. */
  readonly high: Signal<number>
  /**
   * Splits the spectrum from 20 Hz to 20 kHz into up to 120 bands that are equally wide to the ear.
   *
   * ```ts
   * const bands = audio.bands.get(8)
   * bars.each((bar, i) => bar.dimmer.set(bands[i % 8]))
   * ```
   */
  get(count: number): readonly Signal<number>[]
}

/** Something that happens now and then. */
export interface AudioEvent {
  /** Calls a function whenever it does. Returns a function that stops it. */
  on(callback: () => unknown): () => void
}

/**
 * What Iridian hears: the tracks that it plays if `transport.source` is `'audio'`, and otherwise the
 * audio input.
 */
export interface Audio {
  /** How loud it is, from 0 to 1. */
  readonly level: Signal<number>
  readonly bands: AudioBands
  /** A drum, a chord, or anything else that starts to sound. */
  readonly onset: AudioEvent
  /** How fast the music is, in beats per minute. 0 until that is known. */
  readonly bpm: Signal<number>
}

// As in crates/iridian-core/src/audio.rs.
const BANDS = 120
const LOWEST = 20
const HIGHEST = 20_000

/** The quietest, in dB. */
const FLOOR = -60

/** The first band from a frequency on. */
const bandAt = (frequency: number) =>
  Math.round((Math.log(frequency / LOWEST) / Math.log(HIGHEST / LOWEST)) * BANDS)

/** Whether code has used any of this. Until then, Iridian does not listen. */
let used = false
let onsets: number | undefined

function use(): void {
  if (used) return
  used = true
  update()
}

class AudioState extends State<number> {
  constructor() {
    super(0)
  }

  override refresh(): void {
    use()
  }
}

class Band extends AudioState {
  readonly #from: number
  readonly #to: number

  constructor(from: number, to: number) {
    super()
    this.#from = from
    this.#to = to
  }

  hear(bands: readonly number[]): void {
    let power = 0
    // At the ends, only a part of each counts.
    for (let i = Math.floor(this.#from); i < this.#to; i++) {
      power += (bands[i] ?? 0) * (Math.min(i + 1, this.#to) - Math.max(i, this.#from))
    }
    const loudness = 10 * Math.log10(power)
    this.put(Math.min(Math.max(1 - loudness / FLOOR, 0), 1))
  }
}

const level = new AudioState()
const bpm = new AudioState()
const bands: Band[] = []
const splits = new Map<number, readonly Band[]>()
const handlers = new Set<Callback<[]>>()

function band(from: number, to: number): Band {
  const band = new Band(from, to)
  bands.push(band)
  return band
}

function update(): void {
  const heard = bridge().hearAudio()
  level.put(heard.level)
  bpm.put(heard.bpm)
  for (const band of bands) band.hear(heard.bands)
  if (onsets !== undefined && heard.onsets !== onsets) {
    for (const callback of handlers) later(() => callback.run(() => []))
  }
  onsets = heard.onsets
}

onFrame(() => {
  if (used) update()
})

/** What Iridian hears. */
export const audio: Audio = Object.freeze({
  level,
  bpm,
  bands: Object.freeze({
    low: band(0, bandAt(250)),
    mid: band(bandAt(250), bandAt(4000)),
    high: band(bandAt(4000), BANDS),
    get(count: number): readonly Signal<number>[] {
      checkInteger(count, 'The number of bands', 1, BANDS)
      let split = splits.get(count)
      if (!split) {
        const width = BANDS / count
        split = Array.from({ length: count }, (_, i) => band(i * width, (i + 1) * width))
        splits.set(count, Object.freeze(split))
        // Otherwise, they would be silent until the next frame.
        if (used) update()
      }
      return split
    },
  }),
  onset: Object.freeze({
    on(handler: () => unknown): () => void {
      use()
      const callback = new Callback<[]>(handler, 'an onset handler')
      handlers.add(callback)
      return () => {
        if (handlers.delete(callback)) callback.forget()
      }
    },
  }),
})
