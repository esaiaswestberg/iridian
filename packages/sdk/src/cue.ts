import { allAttributes, type AttributeName, layerOwner, type SetOptions } from './attribute'
import { bridge, checkNumber, type CueTiming, insideIridian, type Owner } from './bridge'
import { Callback, now } from './callback'
import { isLoading, onFrame, onRecord } from './frame'
import { play } from './playback'
import { record, Recording, recording } from './recording'
import { State } from './signal'

export interface CueOptions {
  /** How long it takes to fade, in seconds. Defaults to 0. */
  fade?: number
  /** How long some attributes take instead, such as `{ color: 0.5 }`. */
  fades?: { readonly [A in AttributeName]?: number }
  /** How long it waits before it starts to fade, in seconds. Defaults to 0. */
  delay?: number
  /**
   * Goes to the next cue by itself when this one is complete: after some seconds, or on the next
   * beat.
   */
  follow?: number | 'beat'
  /** Whether it releases everything that was set by the cues before. Defaults to `false`. */
  release?: boolean
}

/** A look of a cue stack. */
export interface Cue<Name extends string = string> {
  readonly name: Name
}

export interface CueStackOptions<Name extends string> {
  /** In the order that GO goes through them. */
  cues: readonly Cue<Name>[]
  /** The layer that it is in, or its name. Defaults to `'cues'`. */
  layer?: SetOptions['layer']
  /**
   * Whether what a cue sets stays until another changes it. Otherwise, every cue releases what it does
   * not set. Defaults to `true`.
   */
  tracking?: boolean
}

/** Some looks to step through. Iridian does it, so fades carry on whatever the code does. */
export interface CueStack<Name extends string = string> {
  readonly name: string
  /** The name of the cue that it is at, or `null` if it has not started or is released. */
  readonly current: Name | null
  /**
   * Goes to the next cue, or to the first if it has not started.
   *
   * If the code does this while it loads, it only counts when the stack is new, so that saving does
   * not change where it is.
   */
  go(): void
  /** Goes to the previous cue. */
  back(): void
  /** Goes to a cue by its name. What those in between do is left out. */
  goTo(cue: Name): void
  /**
   * Takes back everything that it has set.
   *
   * @param fade In seconds. Defaults to 0.
   */
  release(fade?: number): void
}

class OwnCue<Name extends string> implements Cue<Name> {
  readonly name: Name
  readonly options: CueOptions
  readonly look: () => unknown

  constructor(name: Name, options: CueOptions, look: () => unknown) {
    this.name = name
    this.options = options
    this.look = look
  }
}

/**
 * Makes a cue for a stack:
 *
 * ```ts
 * cue('Verse', { fade: 2 }, () => {
 *   washes.color.set('blue')
 *   wave.start()
 * })
 * ```
 *
 * The function is called once, when all of the code has run. What it sets is the look of the cue, and
 * everything else that it does happens on GO.
 *
 * @param name Every cue of a stack needs a different one, and it should stay the same.
 */
export function cue<const Name extends string>(name: Name, look?: () => void): Cue<Name>
export function cue<const Name extends string>(
  name: Name,
  options: CueOptions,
  look?: () => void,
): Cue<Name>
export function cue(name: string, options: CueOptions | (() => void) = {}, look?: () => void): Cue {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`A cue's name must be a string, not ${bridge().inspect(name)}`)
  }
  if (typeof options === 'function') return cue(name, {}, options)
  const wrong = (what: string, value: unknown) =>
    new TypeError(`The ${what} of cue '${name}' must not be ${bridge().inspect(value)}`)
  if (typeof options !== 'object' || (options as unknown) === null) throw wrong('options', options)
  const run = look ?? (() => undefined)
  if (typeof run !== 'function') throw wrong('function', run)
  const { fade = 0, fades = {}, delay = 0, follow = 0 } = options
  checkNumber(fade, `The fade of cue '${name}'`)
  checkNumber(delay, `The delay of cue '${name}'`)
  for (const [attribute, fade] of Object.entries(fades)) {
    if (!allAttributes.includes(attribute as AttributeName)) {
      throw new TypeError(`There is no attribute '${attribute}' for cue '${name}' to fade`)
    }
    checkNumber(fade, `The fade of ${attribute} in cue '${name}'`)
  }
  if (typeof follow === 'string' && (follow as string) !== 'beat') throw wrong('follow', follow)
  if (follow !== 'beat') checkNumber(follow, `The follow of cue '${name}'`)
  return new OwnCue(name, options, run)
}

/**
 * Makes a cue stack:
 *
 * ```ts
 * const song = cueStack('Song', {
 *   cues: [
 *     cue('Intro', { fade: 2 }, () => washes.dimmer.set(0.4)),
 *     cue('Verse', { fade: 1 }, () => washes.dimmer.set(0.8)),
 *     cue('Out', { fade: 4, release: true }),
 *   ],
 * })
 * goButton.onPress(() => song.go())
 * ```
 *
 * @param name Every stack needs a different one, and it should stay the same.
 */
export function cueStack<Name extends string>(
  name: string,
  options: CueStackOptions<Name>,
): CueStack<Name> {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`A cue stack's name must be a string, not ${bridge().inspect(name)}`)
  }
  const cues: unknown = (options as unknown as Partial<CueStackOptions<Name>> | undefined)?.cues
  if (!Array.isArray(cues) || !cues.every((cue) => cue instanceof OwnCue)) {
    throw new TypeError(`The cue stack '${name}' needs a list of cues, such as [cue('Intro')]`)
  }
  const list: readonly OwnCue<Name>[] = cues
  const names = list.map((cue) => cue.name)
  const double = names.find((cue, i) => names.indexOf(cue) !== i)
  if (double !== undefined)
    throw new Error(`The cue stack '${name}' has two cues named '${double}'`)
  const { layer = 'cues', tracking = true } = options
  const number = bridge().declareCueStack({ name, layer: layerOwner(layer).name, tracking })
  const stack = new OwnCueStack<Name>(name, number, list)
  stacks.push(stack)
  return stack
}

const stacks: OwnCueStack<string>[] = []

export class OwnCueStack<Name extends string> implements CueStack<Name> {
  readonly name: string
  readonly #number: number
  readonly #cues: readonly OwnCue<Name>[]
  readonly #current: State<Name | null>
  /** What the code does on GO, by the names of the cues. */
  readonly #actions = new Map<string, Callback<[]>>()
  /** How often it had gone to a cue the last time. */
  #steps: number

  constructor(name: string, number: number, cues: readonly OwnCue<Name>[]) {
    this.name = name
    this.#number = number
    this.#cues = cues
    const before = this.#status()
    this.#current = new State(this.#cueOf(before?.current))
    this.#steps = before?.steps ?? 0
  }

  #status() {
    return now().stacks.find(({ name }) => name === this.name)
  }

  #cueOf(name: string | null | undefined): Name | null {
    return this.#cues.find((cue) => cue.name === name)?.name ?? null
  }

  get current(): Name | null {
    return this.#current.value
  }

  go(): void {
    play({ type: 'go', stack: this.name, initial: isInitial() })
  }

  back(): void {
    play({ type: 'back', stack: this.name })
  }

  goTo(cue: Name): void {
    if (this.#cueOf(cue) === null) {
      throw new Error(`The cue stack '${this.name}' has no cue ${bridge().inspect(cue)}`)
    }
    play({ type: 'goTo', stack: this.name, cue, initial: isInitial() })
  }

  release(fade = 0): void {
    checkNumber(fade, 'The fade time')
    play({ type: 'releaseStack', stack: this.name, fade: seconds(fade) })
  }

  /** Finds out what cues do. */
  record(): void {
    for (const { name, options, look } of this.#cues) {
      const owner: Owner = { type: 'cue', stack: this.name, cue: name }
      const recording = new Recording(owner)
      record(recording, look)
      const { fade = 0, fades = {}, delay = 0, follow, release = false } = options
      const timing: CueTiming = {
        name,
        fade: seconds(fade),
        fades: Object.fromEntries(Object.entries(fades).map(([a, fade]) => [a, seconds(fade)])),
        delay: seconds(delay),
        follow:
          follow === undefined ? null : follow === 'beat' ? 'beat' : { after: seconds(follow) },
        release,
      }
      bridge().addCue(this.#number, timing, [...recording.releases], recording.commands)
      const { actions } = recording
      if (actions.length === 0) continue
      const run = () => {
        for (const action of actions) action()
      }
      this.#actions.set(name, new Callback(run, `cue '${name}'`))
    }
  }

  update(): void {
    const status = this.#status()
    if (!status) return
    this.#current.put(this.#cueOf(status.current))
    const count = status.steps - this.#steps
    this.#steps = status.steps
    if (count <= 0) return
    for (const name of status.recent.slice(-count)) this.#actions.get(name)?.run(() => [])
  }
}

const isInitial = () => isLoading() && !recording()

const seconds = (value: number) => Math.min(Math.max(value, 0), 1e6)

if (insideIridian) {
  onRecord(() => {
    for (const stack of stacks) stack.record()
  })
  onFrame(() => {
    for (const stack of stacks) stack.update()
  })
}
