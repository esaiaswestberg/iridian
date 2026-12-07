import { checkNumber, insideIridian } from './bridge'
import { Callback, frameTime } from './callback'
import { onFrame } from './frame'
import { onGo } from './recording'

interface Timer {
  readonly callback: Callback<[]>
  /** In seconds. Nothing if it only runs once. */
  readonly interval: number | undefined
  /** When it runs next, in the time of frames. Nothing until the first frame. */
  due: number | undefined
  /** How long it waits for at first, in seconds. */
  readonly delay: number
}

/** By the numbers that the project's code knows them by. */
const timers = new Map<number, Timer>()
let last = 0
/** Whether there has been a frame, so that the time is known. */
let started = false

/** How long timers can wait, in milliseconds, as in browsers. */
const LONGEST = 2 ** 31 - 1

function start(
  name: 'setTimeout' | 'setInterval',
  callback: () => unknown,
  delay: number | undefined,
): number {
  if (delay !== undefined) checkNumber(delay, `The delay of ${name}`)
  if (onGo(() => void start(name, callback, delay))) return 0
  const seconds = Math.min(Math.max(delay ?? 0, 0), LONGEST) / 1000
  timers.set(++last, {
    callback: new Callback(callback, `a ${name} function`),
    interval: name === 'setInterval' ? seconds : undefined,
    due: started ? frameTime() + seconds : undefined,
    delay: seconds,
  })
  return last
}

function clear(id: number | null | undefined): void {
  const timer = timers.get(id ?? 0)
  if (!timer) return
  timers.delete(id ?? 0)
  timer.callback.forget()
}

/** Half a millisecond, as the times of frames are not exact. */
const TOLERANCE = 0.0005

function run(time: number): void {
  if (!started) {
    // Those from while the code was loading wait from now on.
    started = true
    for (const timer of timers.values()) timer.due = time + timer.delay
  }
  const isDue = ({ due = 0 }: Timer) => due <= time + TOLERANCE
  // Those that are started meanwhile wait for the next frame.
  const now = [...timers].filter(([, timer]) => isDue(timer))
  now.sort(([, a], [, b]) => (a.due ?? 0) - (b.due ?? 0))
  for (const [id, timer] of now) {
    // It may just have been stopped by another.
    if (timers.get(id) !== timer) continue
    const { interval, due = 0 } = timer
    // First, as it may be interrupted.
    if (interval === undefined) timers.delete(id)
    else {
      // If it fell behind, it does not run several times to catch up.
      const missed = interval > 0 ? Math.floor((time + TOLERANCE - due) / interval) : 0
      timer.due = due + (missed + 1) * interval
    }
    timer.callback.run(() => [])
    if (interval === undefined) timer.callback.forget()
  }
}

if (insideIridian) {
  Object.assign(globalThis, {
    setTimeout: (callback: () => unknown, delay?: number) => start('setTimeout', callback, delay),
    setInterval: (callback: () => unknown, delay?: number) => start('setInterval', callback, delay),
    clearTimeout: clear,
    clearInterval: clear,
  })
  onFrame(run)
}
