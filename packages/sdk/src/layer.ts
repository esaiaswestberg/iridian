import { allAttributes, type AttributeName, releaseLayer } from './attribute'
import { bridge, checkNumber } from './bridge'
import { type NumberInput, Parameter } from './parameter'
import { onGo } from './recording'

/** How a layer combines with those below it. */
export type Blend = 'htp' | 'ltp' | 'override' | 'add' | 'multiply'

export interface LayerOptions {
  /** Layers with a higher one are on top. The base layer has 0, and the programmer has 100. */
  priority?: number
  /**
   * With `htp`, the highest value wins. With `ltp`, this layer replaces those below. `override` is like
   * that, but `htp` layers above cannot raise the value either. `add` and `multiply` change the value
   * below.
   *
   * Defaults to `htp` for dimmers and `ltp` for everything else.
   */
  blend?: Blend
  /** What can be set in this layer. Defaults to everything. */
  attributes?: readonly AttributeName[]
  /** How much of it there is, from 0 to 1. Defaults to 1. */
  level?: NumberInput
}

/** Some values that are combined with those of other layers. */
export interface Layer {
  readonly name: string
  /** How much of it there is, from 0 to 1. Can be set to a signal or a function as well. */
  get level(): number
  set level(value: NumberInput)
  /**
   * Releases everything that is set in this layer, so that the layers below show.
   *
   * @param fade In seconds. Defaults to 0.
   */
  release(fade?: number): void
}

/** The layers that always exist, with their priorities. Matches crates/iridian-core/src/layer.rs. */
const builtIn = new Map([
  ['base', 0],
  ['cues', 5],
  ['fx', 10],
])

const layers = new Map<string, OwnLayer>()

/**
 * Makes a layer, to set values in that are combined with those of other layers:
 *
 * ```ts
 * const strobe = layer('strobe', { priority: 50, blend: 'override' })
 * washes.dimmer.set(1, { layer: strobe })
 * ```
 *
 * `base`, `cues` and `fx` always exist, with the priorities 0, 5 and 10.
 *
 * @param name Every layer needs a different one.
 */
export function layer(name: string, options?: LayerOptions): Layer {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`A layer's name must be a string, not ${bridge().inspect(name)}`)
  }
  const known = layers.get(name)
  if (known && options === undefined) return known
  const what = `layer '${name}'`
  const { blend, attributes, level = 1 } = options ?? {}
  const priority = options?.priority ?? builtIn.get(name)
  if (priority === undefined) {
    throw new Error(
      options === undefined
        ? `There is no ${what}. Make one by saying what it is like, such as layer('${name}', { priority: 20 })`
        : `The ${what} needs a priority. Those that are higher are on top`,
    )
  }
  checkNumber(priority, `The priority of ${what}`)
  if (blend !== undefined && !['htp', 'ltp', 'override', 'add', 'multiply'].includes(blend)) {
    throw new TypeError(
      `The blend of ${what} must be 'htp', 'ltp', 'override', 'add' or 'multiply', not ${bridge().inspect(blend)}`,
    )
  }
  if (
    attributes !== undefined &&
    !(
      Array.isArray(attributes) &&
      attributes.every((name: AttributeName) => allAttributes.includes(name))
    )
  ) {
    throw new TypeError(
      `The attributes of ${what} must be a list of attributes, such as ['dimmer'], not ${bridge().inspect(attributes)}`,
    )
  }
  const result = new OwnLayer(name, new Parameter(`The level of ${what}`, level, [0, 1]))
  bridge().declareLayer({
    name,
    priority,
    blend: blend ?? null,
    attributes: attributes ?? null,
    level: result.parameter.number,
  })
  layers.set(name, result)
  return result
}

class OwnLayer implements Layer {
  readonly name: string
  readonly parameter: Parameter

  constructor(name: string, parameter: Parameter) {
    this.name = name
    this.parameter = parameter
  }

  get level(): number {
    return this.parameter.value
  }

  set level(value: NumberInput) {
    this.parameter.set(value)
  }

  release(fade = 0): void {
    checkNumber(fade, 'The fade time')
    if (onGo(() => this.release(fade))) return
    releaseLayer(this.name, fade)
  }
}
