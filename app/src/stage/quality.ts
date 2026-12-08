/** Frames are to take at most this long, in milliseconds. */
const TARGET_MS = 18.5
/** With longer pauses, there was nothing to draw. */
const PAUSE_MS = 250
/** How many frames it takes to tell. */
const FRAMES = 45

/** How many of the pixels there are to draw in each direction. */
const levels = [1, 0.75, 0.5]

/** Frame times, in milliseconds. */
export interface Statistics {
  average: number
  worst: number
}

/** Lowers the resolution if the GPU cannot keep up, and now and then finds out whether it can again. */
export class Quality {
  #level = 0
  #last: number | undefined
  #times: number[] = []
  /** What frames took before it was lowered, if that was just now. */
  #before: number | undefined
  /** When it may be lowered and raised, and how long to wait the next time. */
  #lowerAt = 0
  #raiseAt = 0
  #patience = 10_000
  statistics: Statistics = { average: 0, worst: 0 }

  get scale() {
    return levels[this.#level] ?? 1
  }

  /** Forgets how long it has been, as nothing had to be drawn. */
  pause() {
    this.#last = undefined
  }

  /** A frame is drawn. Returns whether the scale is another one now. */
  frame(now: number): boolean {
    const last = this.#last
    this.#last = now
    if (last === undefined || now - last > PAUSE_MS) return false
    this.#times.push(now - last)
    if (this.#times.length < FRAMES) return false
    const times = this.#times
    this.#times = []
    const average = times.reduce((sum, time) => sum + time, 0) / times.length
    this.statistics = { average, worst: Math.max(...times) }
    // One slow frame says nothing.
    const usual = times.toSorted((a, b) => a - b)[Math.floor(times.length / 2)] ?? 0
    // If frames are only uneven, some come early to make up for those that are late.
    return this.#adjust(now, Math.min(usual, average))
  }

  #adjust(now: number, usual: number): boolean {
    const before = this.#before
    this.#before = undefined
    if (before !== undefined && usual > before * 0.9) {
      // Something else is slow, or frames are limited. It was for nothing.
      this.#lowerAt = this.#later(now)
      this.#level--
      return true
    }
    if (usual > TARGET_MS) {
      if (this.#level === levels.length - 1 || now < this.#lowerAt) return false
      this.#before = usual
      this.#raiseAt = this.#later(now)
      this.#level++
      return true
    }
    if (this.#level === 0 || now < this.#raiseAt) return false
    this.#level--
    return true
  }

  /** Longer each time. */
  #later(now: number) {
    const then = now + this.#patience
    this.#patience = Math.min(this.#patience * 2, 300_000)
    return then
  }
}
