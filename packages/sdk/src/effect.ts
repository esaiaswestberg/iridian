import {
  type AttributeName,
  type AttributeSource,
  layerOwner,
  type SetOptions,
  type SettableAttribute,
} from './attribute'
import { bridge, checkNumber, insideIridian, type Owner } from './bridge'
import { now } from './callback'
import type { AnyFixture } from './fixture'
import { isLoading, onFrame, Source } from './frame'
import { type FixtureSet, Selection } from './group'
import { type NumberInput, Parameter } from './parameter'
import { play, runningEffects } from './playback'
import { recording } from './recording'
import { State } from './signal'

/** What an effect can be for: a fixture, a cell, a group or a selection. */
export type EffectTarget = AnyFixture | FixtureSet<AnyFixture>

/** What an effect does to each attribute. */
export type EffectAttributes<T> = {
  readonly [A in keyof T & AttributeName]?: T[A] extends { set(value: infer In): void } ? In : never
}

export interface EffectOptions<T extends EffectTarget> {
  /** What it is for. */
  target: T
  /** What it does, such as `{ dimmer: sine({ beats: 2 }).fan() }`. */
  attributes: EffectAttributes<T>
  /** The layer that it is in, or its name. Defaults to `'fx'`. */
  layer?: SetOptions['layer']
  /** How long it takes to fade in, in seconds. Defaults to 0. */
  fadeIn?: number
  /** How long it takes to fade out, in seconds. Defaults to 0. */
  fadeOut?: number
  /** How much of it there is, from 0 to 1. Defaults to 1. */
  size?: NumberInput
  /** How much faster it is than usual. Defaults to 1. */
  speed?: NumberInput
  /** A tempo of its own, in beats per minute. Otherwise, it follows `tempo`. */
  bpm?: NumberInput
  /** Whether it carries on when the code changes, if it was running. Defaults to `true`. */
  keepRunningOnReload?: boolean
}

/** Something that can be started and stopped. Iridian runs it, so it carries on whatever the code does. */
export interface Effect {
  readonly name: string
  /** Whether it has been started, and not stopped. */
  readonly running: boolean
  /**
   * Starts it. If the code does this while it loads, it only counts when the effect is new, so that
   * saving does not start what was stopped.
   */
  start(): void
  stop(): void
  /** Stops it if it is running, and starts it if not. */
  toggle(): void
  /** How much of it there is, from 0 to 1. Can be set to a signal or a function as well. */
  get size(): number
  set size(value: NumberInput)
  /** How much faster it is than usual. Can be set to a signal or a function as well. */
  get speed(): number
  set speed(value: NumberInput)
  /** A tempo of its own, or 0 if it has none. Can be set to a signal or a function as well. */
  get bpm(): number
  set bpm(value: NumberInput)
}

/**
 * Makes an effect:
 *
 * ```ts
 * const wave = effect('Wave', {
 *   target: washes,
 *   attributes: { dimmer: sine({ beats: 2 }).fan() },
 *   fadeOut: 2,
 * })
 * wave.start()
 * ```
 *
 * @param name Every effect needs a different one, and it should stay the same.
 */
export function effect<T extends EffectTarget>(name: string, options: EffectOptions<T>): Effect {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`An effect's name must be a string, not ${bridge().inspect(name)}`)
  }
  if (typeof options !== 'object' || options === null) {
    throw new TypeError(
      `The effect '${name}' needs options, such as { target: washes, attributes: { dimmer: sine() } }`,
    )
  }
  const { target, attributes, layer = 'fx', fadeIn = 0, fadeOut = 0 } = options
  const own = new OwnEffect(name, options)
  bridge().declareEffect({
    name,
    layer: layerOwner(layer).name,
    fadeIn: seconds(fadeIn, `The fadeIn of effect '${name}'`),
    fadeOut: seconds(fadeOut, `The fadeOut of effect '${name}'`),
    size: own.parameters.size.number,
    speed: own.parameters.speed.number,
    bpm: own.parameters.bpm.number,
    keep: own.keep,
  })
  effects.push(own)
  if (typeof attributes !== 'object' || (attributes as unknown) === null) {
    throw new TypeError(
      `The effect '${name}' needs attributes, such as { dimmer: sine() }, not ${bridge().inspect(attributes)}`,
    )
  }
  const owner: Owner = { type: 'effect', name }
  for (const [attribute, value] of Object.entries(attributes)) {
    if (value !== undefined) setAttribute(target, attribute as AttributeName, value, owner)
  }
  return own
}

function seconds(value: number, what: string): number {
  checkNumber(value, what)
  return Math.min(Math.max(value, 0), 1e6)
}

/** Sets an attribute of a fixture or a group. */
function setAttribute(target: unknown, name: AttributeName, value: unknown, owner: Owner): void {
  if (target instanceof Selection) {
    target.setAttribute(name, value, owner)
    return
  }
  if (typeof target !== 'object' || target === null || !('toWorld' in target)) {
    throw new TypeError(
      `An effect's target must be a fixture or a group, not ${bridge().inspect(target)}`,
    )
  }
  const fixture = target as AnyFixture
  if (!fixture.has(name)) throw new Error(`Fixture '${fixture.id}' has no ${name}`)
  const attribute = fixture[name] as SettableAttribute
  const source: AttributeSource = new Source(value)
  attribute.setAt(source, { index: 0, count: 1 }, owner)
}

const effects: OwnEffect[] = []

export class OwnEffect implements Effect {
  readonly name: string
  readonly keep: boolean
  readonly parameters: { size: Parameter; speed: Parameter; bpm: Parameter }
  /** Whether it was there before the code was loaded again. */
  readonly known: boolean
  readonly state: State<boolean>
  /** The number of the last command. */
  #told = 0

  constructor(name: string, options: Omit<EffectOptions<never>, 'target' | 'attributes'>) {
    this.name = name
    this.keep = options.keepRunningOnReload ?? true
    const { size = 1, speed = 1, bpm = 0 } = options
    this.parameters = {
      size: new Parameter(`The size of effect '${name}'`, size, [0, 1]),
      speed: new Parameter(`The speed of effect '${name}'`, speed, [-1000, 1000]),
      bpm: new Parameter(`The bpm of effect '${name}'`, bpm, [0, 999]),
    }
    const before = this.keep ? this.#status() : undefined
    this.known = before !== undefined
    this.state = new State(before?.running ?? false)
    runningEffects.set(name, () => this.state.latest() || (this.#status()?.active ?? false))
  }

  #status() {
    return now().effects.find(({ name }) => name === this.name)
  }

  get running(): boolean {
    return this.state.value
  }

  start(): void {
    const initial = isLoading() && !recording()
    const told = play({ type: 'startEffect', name: this.name, initial })
    if (recording()) return
    this.#told = told
    if (!initial || !this.known) this.state.value = true
  }

  stop(): void {
    const told = play({ type: 'stopEffect', name: this.name })
    if (recording()) return
    this.#told = told
    this.state.value = false
  }

  /** A command has stopped it, with others. */
  stopped(told: number): void {
    this.#told = told
    this.state.value = false
  }

  toggle(): void {
    if (recording()) play({ type: 'toggleEffect', name: this.name })
    else if (this.state.latest()) this.stop()
    else this.start()
  }

  get size(): number {
    return this.parameters.size.value
  }

  set size(value: NumberInput) {
    this.parameters.size.set(value)
  }

  get speed(): number {
    return this.parameters.speed.value
  }

  set speed(value: NumberInput) {
    this.parameters.speed.set(value)
  }

  get bpm(): number {
    return this.parameters.bpm.value
  }

  set bpm(value: NumberInput) {
    this.parameters.bpm.set(value)
  }

  update(): void {
    const status = this.#status()
    // Until then, what the code has said is not in there.
    if (status && now().applied >= this.#told) this.state.put(status.running)
  }
}

/**
 * Stops all effects, releases all cue stacks, and clears the programmer, as with the button in the toolbar.
 * What code has set otherwise stays.
 *
 * @param fade How long it takes, in seconds. Defaults to 0.
 */
export function releaseAll(fade = 0): void {
  checkNumber(fade, 'The fade time')
  const told = play({ type: 'releaseAll', fade: seconds(fade, 'The fade time') })
  if (recording()) return
  for (const effect of effects) effect.stopped(told)
}

if (insideIridian) {
  onFrame(() => {
    for (const effect of effects) effect.update()
  })
}
