import { bridge, insideIridian, type SongInfo } from './bridge'
import { now } from './callback'
import { at as atTime, type AtOptions, between as betweenTimes } from './timeline'
import type { TrackOptions, Track } from './track'
import {
  type BarTime,
  checkLoading,
  checkTime,
  type SectionTime,
  type SongTime,
  type TimeInput,
} from './transport'

/** What a section of a song is. */
export type SectionKind =
  'intro' | 'verse' | 'pre-chorus' | 'chorus' | 'bridge' | 'build' | 'drop' | 'breakdown' | 'outro'

/** A section of a song, from its analysis. */
export interface SongSection {
  /** Its kind, if the analysis says. */
  readonly kind: SectionKind | undefined
  /** Its name, if it has one, such as `'Rap'`. */
  readonly name: string | undefined
  /** Such as `'Hook (chorus)'`. */
  readonly label: string
  /** In seconds from the start of the song. */
  readonly start: number
  /** Likewise. Nothing for the last section, if the length of the song is not known. */
  readonly end: number | undefined
  /** How sure the analysis is of the kind, from 0 to 1, if it says. */
  readonly confidence: number | undefined
}

/**
 * A point in a song, for the song's own `at()` and `between()`: seconds from the start of the song,
 * a bar of the song such as `bar(17)`, a section such as `section('chorus', 2)`, or any other time.
 */
export type SongTimeInput = TimeInput

/** When there are hits of something in a song, such as the kick drum. */
export interface Hits {
  /** In seconds from the start of the song. */
  readonly times: readonly number[]
  /** How many there have been, up to where the song is now. */
  count(): number
  /** Seconds since the last of them, or `Infinity` if there has been none. */
  since(): number
  /**
   * 1 at a hit, falling to 0 over `decay` seconds after it:
   *
   * ```ts
   * floor.dimmer.set(() => kicks.flash(0.2))
   * ```
   */
  flash(decay: number): number
}

/** A song on the timeline, with what is known of it from its analysis. */
export interface Song extends Track {
  /** Whether it has an analysis. Without one, it has no bars or sections, and is never loud. */
  readonly analysed: boolean
  /** How long it is, in seconds, if that is known. */
  readonly duration: number | undefined
  /** In order. */
  readonly sections: readonly SongSection[]
  /** The names of its levels, such as `'mix'` or `'vocals'`. */
  readonly levels: readonly string[]
  /** What it has hits of, such as `'kick'`. */
  readonly hitNames: readonly string[]
  /**
   * Has something happen at a point in the song: seconds from its start, `bar(17)`, `section('chorus')`,
   * or any time of the timeline. See `at()`.
   */
  at(time: SongTimeInput, action: () => void, options?: AtOptions): void
  /** Sets values from one point in the song to another. See `between()`. */
  between(from: SongTimeInput, to: SongTimeInput, look: () => void, options?: AtOptions): void
  /**
   * Sets values during a section:
   *
   * ```ts
   * anthem.during(section('chorus', 2), () => wash.color.set('gold'))
   * ```
   */
  during(section: SectionTime, look: () => void, options?: AtOptions): void
  /** A beat of a bar of the song, for anywhere a time goes. */
  bar(bar: number, beat?: number): SongTime
  /** The start of a section of the song, for anywhere a time goes. */
  section(name: string, nth?: number): SongTime
  /** The end of a section of the song, for anywhere a time goes. */
  sectionEnd(name: string, nth?: number): SongTime
  /** Seconds from the start of the song, for anywhere a time goes. */
  time(seconds: number): SongTime
  /**
   * Where the transport is in the song, in seconds from its start. Negative before it, and `NaN` until
   * it is on the timeline.
   */
  position(): number
  /**
   * How loud a part of the song is now, from 0 to 1, such as `'mix'`, `'vocals'` or `'low'`:
   *
   * ```ts
   * front.dimmer.set(() => anthem.level('vocals', 0.2))
   * ```
   *
   * @param smooth The average over this many seconds before now. Light that follows a level exactly
   *   flickers.
   */
  level(name: string, smooth?: number): number
  /** The hits of something, such as `'kick'`, from the analysis. */
  hits(name: string): Hits
}

/** A beat of a bar: `bar(17)` or `bar(17, 3)`. In a song's `at()` and `between()`, a bar of that song. */
export function bar(bar: number, beat?: number): BarTime {
  const time = beat === undefined ? { bar } : { bar, beat }
  checkTime(time)
  return time
}

/**
 * A section of a song, by its name or its kind: `section('chorus', 2)` is the second chorus. For a song's
 * `at()`, `between()` and `during()`. `song.sectionEnd()` is where one ends.
 */
export function section(name: string, nth = 1): SectionTime {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(
      `A section is a name or a kind, such as 'chorus', not ${bridge().inspect(name)}`,
    )
  }
  if (!Number.isInteger(nth) || nth < 1) {
    throw new RangeError(`Sections count from 1, not ${bridge().inspect(nth)}`)
  }
  return { section: name, nth }
}

/** The last of some sorted times that is not after a time, or -1. */
function lastUpTo(times: readonly number[], time: number): number {
  let [low, high, found] = [0, times.length - 1, -1]
  while (low <= high) {
    const middle = (low + high) >> 1
    if (times[middle]! <= time) {
      found = middle
      low = middle + 1
    } else high = middle - 1
  }
  return found
}

class OwnSong implements Song {
  readonly file: string
  readonly start: TimeInput
  readonly analysed: boolean
  readonly duration: number | undefined
  readonly sections: readonly SongSection[]
  readonly levels: readonly string[]
  readonly hitNames: readonly string[]
  readonly #levels: ReadonlyMap<string, Float32Array>
  readonly #rate: number
  readonly #hits: Readonly<Record<string, readonly number[]>>

  constructor(file: string, start: TimeInput, info: SongInfo | null) {
    this.file = file
    this.start = start
    this.analysed = info !== null
    this.duration = info?.duration ?? undefined
    this.sections = (info?.sections ?? []).map((found) =>
      Object.freeze({
        kind: (found.kind ?? undefined) as SectionKind | undefined,
        name: found.name ?? undefined,
        label: found.label,
        start: found.start,
        end: found.end ?? undefined,
        confidence: found.confidence ?? undefined,
      }),
    )
    const levels = Object.entries(info?.levels ?? {})
    this.#levels = new Map(levels.map(([name, values]) => [name, Float32Array.from(values)]))
    this.levels = levels.map(([name]) => name)
    this.#rate = info?.levelRate ?? 1
    this.#hits = info?.hits ?? {}
    this.hitNames = Object.keys(this.#hits)
  }

  /** A point in this song. */
  #place(time: SongTimeInput): TimeInput {
    if (typeof time === 'number') return this.time(time)
    checkTime(time)
    if (typeof time !== 'object' || 'song' in time || 'marker' in time) return time
    if ('section' in time) {
      const { section: name, nth, end } = time
      return { song: this.file, section: name, nth, end: end === true }
    }
    return { song: this.file, ...time }
  }

  at(time: SongTimeInput, action: () => void, options?: AtOptions): void {
    atTime(this.#place(time), action, options)
  }

  between(from: SongTimeInput, to: SongTimeInput, look: () => void, options?: AtOptions): void {
    betweenTimes(this.#place(from), this.#place(to), look, options)
  }

  during(part: SectionTime, look: () => void, options?: AtOptions): void {
    if (typeof part !== 'object' || part === null || typeof part.section !== 'string') {
      throw new TypeError(
        `during() needs a section, such as section('chorus'), not ${bridge().inspect(part)}`,
      )
    }
    const from = this.section(part.section, part.nth)
    betweenTimes(from, this.sectionEnd(part.section, part.nth), look, options)
  }

  bar(bar: number, beat?: number): SongTime {
    const time = beat === undefined ? { song: this.file, bar } : { song: this.file, bar, beat }
    checkTime(time)
    return time
  }

  section(name: string, nth = 1): SongTime {
    const { section: found, nth: which } = section(name, nth)
    return { song: this.file, section: found, nth: which }
  }

  sectionEnd(name: string, nth = 1): SongTime {
    const { section: found, nth: which } = section(name, nth)
    return { song: this.file, section: found, nth: which, end: true }
  }

  time(seconds: number): SongTime {
    const time = { song: this.file, at: seconds }
    checkTime(time)
    return time
  }

  position(): number {
    const { transport } = now()
    const track = transport.tracks.find((track) => track.file === this.file)
    return track === undefined ? NaN : transport.position - track.start
  }

  level(name: string, smooth = 0): number {
    if (!this.analysed) return 0
    const values = this.#levels.get(name)
    if (values === undefined) {
      const known = this.levels.length > 0 ? this.levels.join(', ') : 'none'
      throw new Error(`The analysis of '${this.file}' has no level '${name}'. It has ${known}`)
    }
    const position = this.position()
    if (!Number.isFinite(position)) return 0
    const last = Math.floor(position * this.#rate)
    const count = Math.max(1, Math.round(smooth * this.#rate))
    let sum = 0
    for (let i = last - count + 1; i <= last; i++) sum += values[i] ?? 0
    return sum / count
  }

  hits(name: string): Hits {
    const times = this.#hits[name]
    if (times === undefined && this.analysed) {
      const known = this.hitNames.length > 0 ? this.hitNames.join(', ') : 'none'
      throw new Error(`The analysis of '${this.file}' has no hits of '${name}'. It has ${known}`)
    }
    const list = Object.freeze([...(times ?? [])])
    const since = () => {
      const position = this.position()
      const last = lastUpTo(list, position)
      return last < 0 ? Infinity : position - list[last]!
    }
    return {
      times: list,
      count: () => lastUpTo(list, this.position()) + 1,
      since,
      flash: (decay: number) => {
        const after = since()
        return after > decay ? 0 : (1 - after / decay) ** 2
      },
    }
  }
}

/**
 * Puts a song on the timeline, as `track()` does, with what is known of it from its analysis: its
 * bars, its sections, how loud it is and when there are hits.
 *
 * ```ts
 * const anthem = song('assets/anthem.wav')
 * anthem.at(bar(17), () => drop.go())
 * anthem.during(section('chorus', 2), () => wash.color.set('gold'))
 * ```
 *
 * The analysis is in a file next to the audio, with `.analysis.json` for its extension, such as
 * `assets/song.analysis.json`. Bars and sections are looked up in it whenever the code loads, so a
 * changed analysis moves what is at them.
 */
export function song(file: string, { start = 0, output }: TrackOptions = {}): Song {
  if (typeof file !== 'string' || file === '') {
    throw new TypeError(`A song must be the path of an audio file, not ${bridge().inspect(file)}`)
  }
  checkTime(start)
  if (output !== undefined && typeof output !== 'string') {
    throw new TypeError(
      `The output of a song must be the name of an audio device, not ${bridge().inspect(output)}`,
    )
  }
  checkLoading('Songs')
  const info = insideIridian ? bridge().declareSong({ file, start, output: output ?? null }) : null
  if (insideIridian && info === null) {
    console.warn(`There is no analysis of '${file}' yet, so it has no bars or sections`)
  }
  return new OwnSong(file, start, info)
}
