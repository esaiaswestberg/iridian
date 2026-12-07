import { bridge, checkNumber, clamp } from './bridge'
import { assign, hold, Source } from './frame'
import { onGo } from './recording'
import type { Signal } from './signal'

/** A number, a signal, or a function that returns a number in every frame. */
export type NumberInput = number | Signal<number> | (() => number)

// Matches `GRAND_MASTER` in crates/iridian-core/src/show.rs.
export const GRAND_MASTER = 0
export const TEMPO = 1

/** The number of the next one. */
let next = TEMPO + 1

/** The number for a new one. */
export const newParameter = () => next++

/** A number that Iridian uses in every frame, such as the level of a layer. */
export class Parameter {
  readonly number: number
  readonly #what: string
  readonly #range: readonly [number, number]
  readonly #target: number
  #value = 0

  /** @param what Describes it, such as "The level of layer 'fx'". */
  constructor(
    what: string,
    initial: NumberInput,
    range: readonly [number, number],
    number = next++,
  ) {
    this.number = number
    this.#what = what
    this.#range = range
    this.#target = bridge().target({ type: 'parameter', number, what: lowerFirst(what) })
    this.set(initial)
  }

  set(input: NumberInput): void {
    if (onGo(() => this.set(input))) return
    assign(
      this.#target,
      new Source<number, unknown>(input),
      (value) => {
        checkNumber(value, this.#what)
        this.#value = clamp(value, ...this.#range)
        bridge().setValue(this.#target, this.#value)
      },
      () => undefined,
    )
  }

  /** Has nothing change it any more. */
  hold(): void {
    hold(this.#target)
  }

  /** The latest value. */
  get value(): number {
    return this.#value
  }
}

const lowerFirst = (text: string) => text.slice(0, 1).toLowerCase() + text.slice(1)
