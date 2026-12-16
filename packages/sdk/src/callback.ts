import { bridge, insideIridian, type Moment } from './bridge'

/** How a function of the project is doing. */
export interface Health {
  /** Whether it took too long, and is not to be called again. */
  stopped: boolean
  /** When it last failed. */
  failed: number
}

export const healthy = (): Health => ({ stopped: false, failed: -Infinity })

/** An error is only reported if the function has worked for this long, in seconds. */
const REPORT_AFTER = 5

const START: Moment = {
  time: 0,
  beat: 0,
  bpm: 120,
  tempoSource: 'manual',
  linkPeers: 0,
  declaredBpm: null,
  applied: 0,
  effects: [],
  stacks: [],
  transport: {
    source: 'internal',
    position: 0,
    timecode: '00:00:00:00',
    playing: false,
    signal: 'none',
    fired: 0,
    recent: [],
    tracks: [],
  },
}
let current = insideIridian ? bridge().now() : START

/** The frame that is being computed. */
export function now(): Moment {
  return current
}

/** The time of the frame that is being computed, in seconds. */
export function frameTime(): number {
  return current.time
}

/** There is a new frame. */
export function updateNow(): void {
  current = bridge().now()
}

/** Reports what a function has thrown, unless that happens all the time. */
export function reportFailure(number: number, health: Health, error: unknown): void {
  if (frameTime() - health.failed > REPORT_AFTER) bridge().functionFailed(number, error)
  health.failed = frameTime()
}

/** By their numbers. */
const callbacks = new Map<number, Callback<never>>()

/**
 * A function of the project that is called when something happens. It can throw or hang without
 * affecting anything else.
 */
export class Callback<Args extends unknown[]> {
  readonly #function: (...args: Args) => unknown
  readonly #number: number
  readonly #health = healthy()

  /** @param what Describes it in errors, such as "an onChange handler". */
  constructor(callback: (...args: Args) => unknown, what: string) {
    if (typeof callback !== 'function') {
      throw new TypeError(`This must be a function, not ${bridge().inspect(callback)}`)
    }
    this.#function = callback
    this.#number = bridge().callback(what)
    callbacks.set(this.#number, this)
  }

  /** @param args Computes the arguments, which counts as part of calling it. */
  run(args: () => Args | undefined): void {
    if (this.#health.stopped) return
    bridge().begin(this.#number)
    try {
      const values = args()
      if (values) this.#function(...values)
    } catch (error) {
      reportFailure(this.#number, this.#health, error)
    }
    bridge().begin(-1)
  }

  /** It will not be called again. */
  forget(): void {
    this.#health.stopped = true
    callbacks.delete(this.#number)
    bridge().forget(this.#number)
  }

  stop(): void {
    this.#health.stopped = true
  }
}

/** The callback with a number took too long. */
export function stopCallback(number: number): void {
  callbacks.get(number)?.stop()
}
