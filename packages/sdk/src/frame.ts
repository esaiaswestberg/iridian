import { bridge, insideIridian } from './bridge'
import { frameTime, type Health, healthy, reportFailure, stopCallback, updateNow } from './callback'
import { freeze, Readable, recover, settle, type Signal, thaw } from './signal'

/** What something can be set to: a value, a signal, or a function that returns a value in every frame. */
export type SourceInput<T, C> = T | Signal<T> | ((context: C) => T)

/**
 * What something is set to. The same source can set several targets, such as all fixtures of a
 * group.
 */
export class Source<T, C> {
  readonly value: T | undefined
  readonly compute: ((context: C) => T) | undefined
  /** How the function is doing. */
  readonly health: Health

  constructor(input: SourceInput<T, C>, health: Health = healthy()) {
    this.health = health
    if (input instanceof Readable) this.compute = () => (input as Signal<T>).value
    else if (typeof input === 'function') this.compute = input as (context: C) => T
    else this.value = input as T
  }
}

/** A function that sets a target in every frame. */
interface FrameFunction {
  readonly health: Health
  run(): void
}

/** By the number of the target they set. */
const functions = new Map<number, FrameFunction>()

if (insideIridian) bridge().onFrame(runFrame)

/**
 * Sets a target.
 *
 * @param write Sets the target to a value. Throws if it is wrong.
 * @param context What functions receive.
 * @param active Whether it matters what they return.
 */
export function assign<T, C>(
  target: number,
  source: Source<T, C>,
  write: (value: T) => void,
  context: () => C,
  active: () => boolean = () => true,
): void {
  const { compute } = source
  if (compute) {
    const run = () => {
      // Otherwise, the first frame in which it is would have nothing.
      if (isLoading() || active()) write(compute(context()))
    }
    functions.set(target, { health: source.health, run })
    bridge().setFunction(target)
  } else {
    write(source.value as T)
    functions.delete(target)
  }
}

/**
 * Sets a target once, when all fixtures are known.
 *
 * @param set Returns false if it does not set it after all.
 */
export function assignLater(target: number, set: () => boolean): void {
  if (!isLoading()) {
    if (set()) functions.delete(target)
    return
  }
  const before = functions.get(target)
  const run = () => {
    if (set() || !before) functions.delete(target)
    else {
      functions.set(target, before)
      before.run()
    }
  }
  functions.set(target, { health: before?.health ?? healthy(), run })
  bridge().setFunction(target)
}

/** Has nothing set a target any more. Its value fades out, in seconds. */
export function unassign(target: number, fade: number): void {
  functions.delete(target)
  bridge().release(target, frameTime(), fade)
}

/** The function that sets a target, if any. */
export function functionOf(target: number): (() => void) | undefined {
  const entry = functions.get(target)
  return entry && (() => entry.run())
}

/** Has no function set a target any more. It keeps its value. */
export function hold(target: number): void {
  functions.delete(target)
}

/** A source whose function is only called once per frame, however many targets it sets. */
export function once<T, C>(source: Source<T, C>): Source<T, C> {
  const { compute } = source
  if (!compute) return source
  let time: number | undefined
  let result: { value: T } | { error: unknown } | undefined
  return new Source<T, C>((context: C) => {
    if (frameTime() !== time || !result) {
      time = frameTime()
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

/** Called once all of the project's code has run, before any functions are. */
const recordListeners: (() => void)[] = []

/** Calls a function once all of the project's code has run, to have it set more. */
export function onRecord(listener: () => void): void {
  recordListeners.push(listener)
}

/** Called when everything is set. */
const loadedListeners: (() => void)[] = []

let loading = true

/** Whether the project's code is still loading. */
export function isLoading(): boolean {
  return loading
}

/** Calls a function once all of the project's code has run. */
export function onLoaded(listener: () => void): void {
  loadedListeners.push(listener)
}

/** What happens in every frame before functions are called, in this order. */
const hooks: ((time: number) => void)[] = []

export function onFrame(hook: (time: number) => void): void {
  hooks.push(hook)
}

/** What happens at the end of every frame, when all values are final. */
const endHooks: (() => void)[] = []

/** Calls a function at the end of every frame. It must not call the project's code. */
export function onFrameEnd(hook: () => void): void {
  endHooks.push(hook)
}

/**
 * Computes a frame. Iridian calls this in every frame, and once when all code has run.
 *
 * First, what has happened since the last frame is taken in, and handlers are called. They see each
 * other's changes. Then everything that is set by functions is computed, and they all see the same
 * values: what they change waits until they are done.
 *
 * This can be interrupted at any point, if something takes too long.
 *
 * @param time The time of the frame that this is for, in seconds.
 * @param stopped What took too long in the last frame: a target or a callback, or -1.
 * @param whileLoading Whether errors are to be thrown, as the code is still loading.
 */
function runFrame(time: number, stopped: number, whileLoading: boolean): void {
  const iridian = bridge()
  updateNow()
  const culprit = functions.get(stopped)
  if (culprit) culprit.health.stopped = true
  stopCallback(stopped)
  if (interrupted) {
    recover()
    thaw()
  }
  interrupted = true
  loading = whileLoading
  if (!whileLoading) {
    for (const hook of hooks) hook(time)
    settle()
  }
  if (whileLoading) for (const listener of recordListeners) listener()
  freeze()
  // A copy, as functions may set others. One that kept adding to the original would never end.
  for (const [target, entry] of [...functions]) {
    const { health } = entry
    if (health.stopped || functions.get(target) !== entry) continue
    iridian.begin(target)
    try {
      entry.run()
    } catch (error) {
      if (whileLoading) throw error
      // It may fail in every frame, and for every target.
      reportFailure(target, health, error)
    }
  }
  iridian.begin(-1)
  thaw()
  if (whileLoading) for (const listener of loadedListeners) listener()
  else for (const hook of endHooks) hook()
  interrupted = false
}

/** Whether the last frame was not computed to the end. */
let interrupted = false
