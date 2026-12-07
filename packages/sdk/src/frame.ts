import { bridge, insideIridian } from './bridge'

/** A function that sets a target in every frame. */
interface FrameFunction {
  run(time: number): void
  /** Whether it took too long, and is not to be called again. */
  stopped: boolean
  failing: boolean
  /** When an error was last reported. */
  reported: number
}

/** By the number of the target they set. */
const functions = new Map<number, FrameFunction>()

/** How often errors of the same function are reported, in seconds. */
const REPORT_INTERVAL = 5

if (insideIridian) bridge().onFrame(runFrame)

/**
 * Sets a target to a value, or to whatever a function returns in every frame.
 *
 * @param write Sets the target. Throws if the value is wrong.
 * @param context What the function receives.
 */
export function assign<T, C>(
  target: number,
  value: T | ((context: C) => T),
  write: (value: T) => void,
  context: (time: number) => C,
): void {
  if (typeof value === 'function') {
    const compute = value as (context: C) => T
    const run = (time: number) => write(compute(context(time)))
    functions.set(target, { run, stopped: false, failing: false, reported: -Infinity })
    bridge().setFunction(target)
  } else {
    write(value)
    functions.delete(target)
  }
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
  if (culprit) culprit.stopped = true
  // A copy, as functions may set others. One that kept adding to the original would never end.
  for (const [target, entry] of [...functions]) {
    if (entry.stopped || functions.get(target) !== entry) continue
    iridian.begin(target)
    try {
      entry.run(time)
      entry.failing = false
    } catch (error) {
      if (loading) throw error
      // It may fail in every frame, or in every other.
      if (!entry.failing && time - entry.reported >= REPORT_INTERVAL) {
        entry.reported = time
        iridian.functionFailed(target, error)
      }
      entry.failing = true
    }
  }
  iridian.begin(-1)
}
