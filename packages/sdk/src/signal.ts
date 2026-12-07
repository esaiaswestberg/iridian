import { bridge } from './bridge'
import { Callback } from './callback'
import { onGo, recording } from './recording'

/** A value that changes over time, such as that of a fader. */
export interface Signal<T> {
  readonly value: T
  /**
   * Calls a function when the value has changed, at most once per frame unless other handlers change
   * it again. Returns a function that stops it.
   */
  onChange(callback: (value: T, previous: T) => void): () => void
}

/** A signal that code can change. */
export interface WritableSignal<T> extends Signal<T> {
  value: T
}

/** Goes up with every change of any signal. */
let revision = 0
/** The computed signal that is being computed, if any. */
let active: Computed<unknown> | undefined
/** Those that are being computed or compared, from the outermost. */
let running: Computed<unknown>[] = []
/** Whether the functions for a frame are running, which all have to see the same values. */
let frozen = false
/** What they have changed. */
const pending = new Map<State<unknown>, unknown>()

/** Has a signal told of what is read from now on. Returns the one that was told before. */
function activate(signal: Computed<unknown>): Computed<unknown> | undefined {
  const outer = active
  active = signal
  return outer
}

/** What all signals have in common. */
export abstract class Readable<T> implements Signal<T> {
  /** Goes up whenever the value changes. */
  version = 0

  /** Brings the value up to date. */
  abstract refresh(): void

  /** The value as of the last refresh. Throws if there is none. */
  abstract latest(): T

  protected read(): T {
    this.refresh()
    recording()?.onRead()
    active?.dependsOn(this)
    return this.latest()
  }

  get value(): T {
    return this.read()
  }

  onChange(callback: (value: T, previous: T) => void): () => void {
    return watch(this, callback)
  }
}

/** A signal that is changed from elsewhere. */
export class State<T> extends Readable<T> implements WritableSignal<T> {
  #value: T

  constructor(value: T) {
    super()
    this.#value = value
  }

  override refresh(): void {}

  override latest(): T {
    return this.#value
  }

  override get value(): T {
    return this.read()
  }

  override set value(value: T) {
    this.write(value)
  }

  /** Changes the value, on behalf of the project's code. */
  protected write(value: T): void {
    if (onGo(() => this.write(value))) return
    if (active) throw new Error('A computed signal must not change other signals')
    if (frozen) pending.set(this, value)
    else this.put(value)
  }

  /** Changes the value at once. */
  put(value: T): void {
    if (this.same(value, this.#value)) return
    this.#value = value
    this.version++
    revision++
  }

  protected same(a: T, b: T): boolean {
    return Object.is(a, b)
  }
}

/** A signal whose value follows from others. Only computed when needed, and never out of date. */
export class Computed<T> extends Readable<T> {
  readonly #function: () => T
  #result: { value: T } | { error: unknown } | undefined
  /** What it was computed from, with their versions. */
  #dependencies = new Map<Readable<unknown>, number>()
  /** Up to which revision it is known to be up to date. */
  #checked = -1

  constructor(compute: () => T) {
    super()
    this.#function = compute
  }

  dependsOn(signal: Readable<unknown>): void {
    this.#dependencies.set(signal, signal.version)
  }

  /** It may have been interrupted. */
  reset(): void {
    this.#result = undefined
  }

  override refresh(): void {
    if (this.#result && this.#checked === revision) return
    if (running.includes(this)) throw new Error('A computed signal depends on itself')
    running.push(this)
    try {
      if (!this.#result || this.#isOutdated()) this.#compute()
    } finally {
      running.pop()
    }
    this.#checked = revision
  }

  #isOutdated(): boolean {
    for (const [signal, version] of this.#dependencies) {
      signal.refresh()
      if (signal.version !== version) return true
    }
    return false
  }

  #compute(): void {
    const before = this.#result
    this.#dependencies.clear()
    const outer = activate(this)
    try {
      this.#result = { value: this.#function() }
    } catch (error) {
      this.#result = { error }
    } finally {
      active = outer
    }
    const after = this.#result
    const same =
      before && 'value' in before && 'value' in after && Object.is(before.value, after.value)
    if (!same) this.version++
  }

  override latest(): T {
    if (!this.#result) throw new Error('A computed signal depends on itself')
    if ('error' in this.#result) throw this.#result.error
    return this.#result.value
  }
}

/**
 * Makes a signal of your own:
 *
 * ```ts
 * const song = signal(1)
 * song.value += 1
 * ```
 */
export function signal<T>(value: T): WritableSignal<T> {
  return new State(value)
}

/**
 * Makes a signal from others. It changes whenever they do:
 *
 * ```ts
 * const half = computed(() => master.value * 0.5)
 * ```
 */
export function computed<T>(compute: () => T): Signal<T> {
  if (typeof compute !== 'function') {
    throw new TypeError(`computed() needs a function, not ${bridge().inspect(compute)}`)
  }
  return new Computed(compute)
}

/**
 * Calls a function when a signal has changed, or what a function makes of some:
 *
 * ```ts
 * onChange(master, (value) => console.log(value))
 * onChange(() => master.value > 0.5, (loud) => console.log(loud))
 * ```
 *
 * Returns a function that stops it.
 */
export function onChange<T>(
  source: Signal<T> | (() => T),
  callback: (value: T, previous: T) => void,
): () => void {
  if (typeof source === 'function') return watch(new Computed(source), callback)
  if (source instanceof Readable) return watch(source as Readable<T>, callback)
  throw new TypeError(`onChange() needs a signal or a function, not ${bridge().inspect(source)}`)
}

interface Watcher {
  check(): void
}

const watchers = new Set<Watcher>()
/** Up to which revision handlers have been called. */
let settled = 0

function watch<T>(source: Readable<T>, handler: (value: T, previous: T) => void): () => void {
  const callback = new Callback(handler, 'an onChange handler')
  source.refresh()
  let previous = source.latest()
  let version = source.version
  const watcher = {
    check() {
      // Computing it can fail or hang, too.
      callback.run(() => {
        source.refresh()
        if (source.version === version) return undefined
        version = source.version
        const before = previous
        const value = source.latest()
        previous = value
        return Object.is(value, before) ? undefined : [value, before]
      })
    },
  }
  watchers.add(watcher)
  return () => {
    if (watchers.delete(watcher)) callback.forget()
  }
}

/** Handlers that change what others wait for can do so this often. */
const MOST_ROUNDS = 100

/** Calls the handlers of everything that has changed. */
export function settle(): void {
  for (let round = 0; settled !== revision; round++) {
    settled = revision
    if (round === MOST_ROUNDS) {
      console.error('onChange handlers keep changing what others react to, without end')
      return
    }
    for (const watcher of [...watchers]) if (watchers.has(watcher)) watcher.check()
  }
}

/** From now on, changes wait until `thaw`. */
export function freeze(): void {
  frozen = true
}

export function thaw(): void {
  frozen = false
  for (const [state, value] of pending) state.put(value)
  pending.clear()
}

/** What ran before may have been interrupted at any point. */
export function recover(): void {
  for (const computed of running) computed.reset()
  running = []
  active = undefined
  settled = -1
}
