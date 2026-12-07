import { bridge, insideIridian } from './bridge'

/**
 * What something is set to: a value, or a function that returns one in every frame. The same source
 * can set several targets, such as all fixtures of a group.
 */
export class Source<T, C> {
  readonly value: T | undefined
  readonly compute: ((context: C) => T) | undefined
  /** How the function is doing. */
  readonly health: Health

  constructor(
    input: T | ((context: C) => T),
    health: Health = { stopped: false, failed: -Infinity },
  ) {
    this.health = health
    if (typeof input === 'function') this.compute = input as (context: C) => T
    else this.value = input
  }
}

interface Health {
  /** Whether it took too long, and is not to be called again. */
  stopped: boolean
  /** When it last failed. */
  failed: number
}

/** A function that sets a target in every frame. */
interface FrameFunction {
  readonly health: Health
  run(time: number): void
}

/** By the number of the target they set. */
const functions = new Map<number, FrameFunction>()

/** An error is only reported if the function has worked for this long, in seconds. */
const REPORT_AFTER = 5

if (insideIridian) bridge().onFrame(runFrame)

/**
 * Sets a target.
 *
 * @param write Sets the target to a value. Throws if it is wrong.
 * @param context What functions receive.
 */
export function assign<T, C>(
  target: number,
  source: Source<T, C>,
  write: (value: T) => void,
  context: (time: number) => C,
): void {
  const { compute } = source
  if (compute) {
    const run = (time: number) => write(compute(context(time)))
    functions.set(target, { health: source.health, run })
    bridge().setFunction(target)
  } else {
    write(source.value as T)
    functions.delete(target)
  }
}

/** A source whose function is only called once per frame, however many targets it sets. */
export function once<T, C extends { time: number }>(source: Source<T, C>): Source<T, C> {
  const { compute } = source
  if (!compute) return source
  let time: number | undefined
  let result: { value: T } | { error: unknown } | undefined
  return new Source<T, C>((context: C) => {
    if (context.time !== time || !result) {
      time = context.time
      try {
        result = { value: compute(context) }
      } catch (error) {
        result = { error }
      }
    }
    if ('error' in result) throw result.error
    return result.value
  }, source.health)
}

const loadedListeners: (() => void)[] = []

/** Calls a function once all of the project's code has run. */
export function onLoaded(listener: () => void): void {
  loadedListeners.push(listener)
}

/**
 * Calls every function. Iridian calls this in every frame, and once when all code has run.
 *
 * @param time The time of the frame that this is for, in seconds.
 * @param stopped The target of the function that took too long in the last frame, or -1.
 * @param loading Whether errors are to be thrown, as the code is still loading.
 */
function runFrame(time: number, stopped: number, loading: boolean): void {
  const iridian = bridge()
  const culprit = functions.get(stopped)
  if (culprit) culprit.health.stopped = true
  // A copy, as functions may set others. One that kept adding to the original would never end.
  for (const [target, entry] of [...functions]) {
    const { health } = entry
    if (health.stopped || functions.get(target) !== entry) continue
    iridian.begin(target)
    try {
      entry.run(time)
    } catch (error) {
      if (loading) throw error
      // It may fail in every frame, and for every target.
      if (time - health.failed > REPORT_AFTER) iridian.functionFailed(target, error)
      health.failed = time
    }
  }
  iridian.begin(-1)
  if (loading) for (const listener of loadedListeners) listener()
}
