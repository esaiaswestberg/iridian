import {
  bridge,
  checkInteger,
  checkNumber,
  type ControlDeclaration,
  type ControlKind,
} from './bridge'
import { color, type ColorInput } from './color'
import {
  type Button,
  ColorControl,
  type ColorPicker,
  type Encoder,
  EventButton,
  type Fader,
  fromColor,
  NumberControl,
  type Select,
  SelectControl,
  SwitchButton,
  type TriggerButton,
  type XY,
  XYControl,
  type XYValue,
} from './control'
import { type CueStack, OwnCueStack } from './cue'

export interface SurfaceOptions {
  /** How many columns and rows it has, up to 64 each. Defaults to 12 × 8. */
  grid?: readonly [columns: number, rows: number]
  /** The colour of its tab and controls, as a code such as `'#7a3cff'`. */
  color?: `#${string}`
}

/** Where a control is. */
export interface Placement {
  /** The column and row of its top left corner, from 0. */
  at: readonly [column: number, row: number]
  /** How many columns and rows it covers. Defaults to 1 × 1. */
  size?: readonly [columns: number, rows: number]
}

/** A page of controls. */
export interface Surface {
  readonly name: string
  /** Adds a text. */
  label(text: string, options: Placement): void
  /** Adds a slider. */
  fader(label: string, options: FaderOptions): Fader
  /** Adds a knob. */
  encoder(label: string, options: EncoderOptions): Encoder
  /** Adds a button that only makes things happen when it is pressed. */
  button(label: string, options: TriggerButtonOptions): TriggerButton
  /** Adds a button that is on or off. */
  button(label: string, options: ButtonOptions): Button
  /** Adds an area with a point that can be moved, such as for pan and tilt. */
  xy(label: string, options: XYOptions): XY
  /** Adds colours to choose from. */
  colorPicker(label: string, options: ColorPickerOptions): ColorPicker
  /** Adds a few options to choose from. */
  select<const T extends string>(label: string, options: SelectOptions<T>): Select<T>
  /** Adds the cues of a stack, with GO and BACK. */
  cueStack(stack: CueStack, options: CueStackControlOptions): void
}

const DEFAULT_GRID = [12, 8] as const

/**
 * Adds a tab to the Surfaces panel, for controls:
 *
 * ```ts
 * const main = surface('Main', { grid: [12, 8] })
 * ```
 *
 * @param name Every surface needs a different one.
 */
export function surface(name: string, options: SurfaceOptions = {}): Surface {
  if (typeof name !== 'string' || name === '') {
    throw new TypeError(`A surface's name must be a string, not ${bridge().inspect(name)}`)
  }
  const { grid = DEFAULT_GRID, color } = options
  const [columns, rows] = pair(grid, `The grid of surface '${name}'`)
  checkInteger(columns, `The number of columns of surface '${name}'`, 1, 64)
  checkInteger(rows, `The number of rows of surface '${name}'`, 1, 64)
  if (color !== undefined && !/^#([\da-f]{3}|[\da-f]{6})$/i.test(color)) {
    throw new TypeError(
      `The colour of surface '${name}' must be a code such as '#7a3cff', not ${bridge().inspect(color)}`,
    )
  }
  const number = bridge().declareSurface(name, columns, rows, color ?? null)
  return new SurfaceWithControls(name, number)
}

/** What all controls have in common. */
export interface ControlOptions extends Placement {
  /**
   * Tells the control apart from others on the surface, so that it keeps its value when the code
   * changes. Defaults to the label.
   */
  id?: string
  /**
   * A key that operates the control, such as `'q'`, `'1'`, `'F5'` or `'Space'`. It presses a button, goes
   * to the next option of a select, and focuses other controls, for use with the arrow keys.
   */
  key?: string
  /** Whether the control keeps its value when the code changes or Iridian restarts. Defaults to `true`. */
  persist?: boolean
}

export interface FaderOptions extends ControlOptions {
  /** The lowest and the highest value. Defaults to 0 and 1. */
  range?: readonly [number, number]
  /** Its value at first. Defaults to the lowest one. */
  default?: number
  /** Shown after the value, such as `'BPM'`. */
  unit?: string
  /** It only moves to multiples of this. */
  step?: number
}

export interface EncoderOptions extends ControlOptions {
  /** The lowest and the highest value. Defaults to 0 and 1. `null` if it can be turned forever. */
  range?: readonly [number, number] | null
  /** Its value at first. Defaults to the lowest one, or 0. */
  default?: number
  /** Shown after the value, such as `'°'`. */
  unit?: string
  /** How much the value changes at a time. Defaults to a hundredth of the range, or 1. */
  step?: number
}

export interface ButtonOptions extends ControlOptions {
  /** With `flash`, it is on while it is held. With `toggle`, pressing it turns it on or off. Defaults to `flash`. */
  mode?: 'flash' | 'toggle'
  /** Whether a toggle is on at first. Defaults to `false`. */
  default?: boolean
}

export interface TriggerButtonOptions extends ControlOptions {
  mode: 'trigger'
}

export interface XYOptions extends ControlOptions {
  /** The lowest and the highest value from left to right. Defaults to 0 and 1. */
  x?: readonly [number, number]
  /** The lowest and the highest value from bottom to top. Defaults to 0 and 1. */
  y?: readonly [number, number]
  /** Its value at first. Defaults to the middle. */
  default?: XYValue
}

export interface ColorPickerOptions extends ControlOptions {
  /** Its value at first. Defaults to white. */
  default?: ColorInput
}

export interface SelectOptions<T extends string> extends ControlOptions {
  options: readonly T[]
  /** Its value at first. Defaults to the first one. */
  default?: NoInfer<T>
}

export interface CueStackControlOptions extends Placement {
  /** A key for GO, such as `'Space'`. */
  key?: string
}

class SurfaceWithControls implements Surface {
  readonly name: string
  readonly #number: number

  constructor(name: string, number: number) {
    this.name = name
    this.#number = number
  }

  /** Returns a number that stands for the control. */
  #declare(label: string, options: ControlOptions, kind: ControlKind): number {
    if (typeof label !== 'string' || label === '') {
      throw new TypeError(
        `A control on surface '${this.name}' needs a label, not ${bridge().inspect(label)}`,
      )
    }
    const what = `'${label}' on surface '${this.name}'`
    if (typeof options !== 'object' || options === null) {
      throw new TypeError(`${what} needs options that say where it is, such as { at: [0, 0] }`)
    }
    const [column, row] = pair(options.at, `The place of ${what}`)
    const [columns, rows] = pair(options.size ?? [1, 1], `The size of ${what}`)
    checkInteger(column, `The column of ${what}`, 0, 63)
    checkInteger(row, `The row of ${what}`, 0, 63)
    checkInteger(columns, `The width of ${what}`, 1, 64)
    checkInteger(rows, `The height of ${what}`, 1, 64)
    const { id = label, key = null, persist = true } = options
    if (typeof id !== 'string' || id === '') {
      throw new TypeError(`The id of ${what} must be a string, not ${bridge().inspect(id)}`)
    }
    if (key !== null && (typeof key !== 'string' || key === '')) {
      throw new TypeError(
        `The key of ${what} must be a string such as 'q' or 'Space', not ${bridge().inspect(key)}`,
      )
    }
    const declaration: ControlDeclaration = {
      surface: this.#number,
      id,
      label,
      at: [column, row],
      size: [columns, rows],
      key,
      persist: Boolean(persist),
      kind,
    }
    return bridge().declareControl(declaration)
  }

  label(text: string, options: Placement): void {
    this.#declare(text, options, { type: 'label' })
  }

  fader(label: string, options: FaderOptions): Fader {
    const what = `'${label}' on surface '${this.name}'`
    const { unit = null, step } = options ?? {}
    const range = checkRange(options?.range ?? [0, 1], what)
    const value = options?.default ?? range[0]
    checkDefault(value, range, what)
    checkStep(step, what)
    const kind = { type: 'fader', range, default: value, unit, step: step ?? null } as const
    const number = this.#declare(label, options, kind)
    return new NumberControl(number, label, what, range, kind.step) as NumberControl & Fader
  }

  encoder(label: string, options: EncoderOptions): Encoder {
    const what = `'${label}' on surface '${this.name}'`
    const { unit = null } = options ?? {}
    const range = options?.range === null ? null : checkRange(options?.range ?? [0, 1], what)
    const value = options?.default ?? range?.[0] ?? 0
    checkDefault(value, range ?? [-Number.MAX_VALUE, Number.MAX_VALUE], what)
    checkStep(options?.step, what)
    const step = options?.step ?? (range ? (range[1] - range[0]) / 100 : 1)
    const kind = { type: 'encoder', range, default: value, unit, step } as const
    const number = this.#declare(label, options, kind)
    return new NumberControl(number, label, what, range, step)
  }

  button(label: string, options: TriggerButtonOptions): TriggerButton
  button(label: string, options: ButtonOptions): Button
  button(label: string, options: ButtonOptions | TriggerButtonOptions): Button | TriggerButton {
    const what = `'${label}' on surface '${this.name}'`
    const mode = options?.mode ?? 'flash'
    if (mode !== 'flash' && mode !== 'toggle' && mode !== 'trigger') {
      throw new TypeError(
        `The mode of ${what} must be 'flash', 'toggle' or 'trigger', not ${bridge().inspect(mode)}`,
      )
    }
    const on = mode === 'toggle' && Boolean((options as ButtonOptions).default)
    const number = this.#declare(label, options, { type: 'button', mode, default: on })
    return mode === 'trigger'
      ? new EventButton(number, label)
      : new SwitchButton(number, label, what, mode)
  }

  xy(label: string, options: XYOptions): XY {
    const what = `'${label}' on surface '${this.name}'`
    const x = checkRange(options?.x ?? [0, 1], `${what} (x)`)
    const y = checkRange(options?.y ?? [0, 1], `${what} (y)`)
    const value = options?.default ?? { x: (x[0] + x[1]) / 2, y: (y[0] + y[1]) / 2 }
    checkDefault(value.x, x, `${what} (x)`)
    checkDefault(value.y, y, `${what} (y)`)
    const number = this.#declare(label, options, {
      type: 'xy',
      x,
      y,
      default: { x: value.x, y: value.y },
    })
    return new XYControl(number, label, what, { x, y })
  }

  colorPicker(label: string, options: ColorPickerOptions): ColorPicker {
    const what = `'${label}' on surface '${this.name}'`
    const value = fromColor(color(options?.default ?? 'white'))
    const number = this.#declare(label, options, { type: 'colorPicker', default: value })
    return new ColorControl(number, label, what)
  }

  select<const T extends string>(label: string, options: SelectOptions<T>): Select<T> {
    const what = `'${label}' on surface '${this.name}'`
    const choices: readonly T[] = Array.isArray(options?.options)
      ? (options.options as readonly T[])
      : []
    const first = choices[0]
    if (first === undefined || !choices.every((choice) => typeof choice === 'string')) {
      throw new TypeError(
        `The options of ${what} must be texts, such as ['a', 'b'], not ${bridge().inspect(options?.options)}`,
      )
    }
    if (new Set(choices).size < choices.length) {
      throw new TypeError(`${what} has the same option twice`)
    }
    const value = options.default ?? first
    if (!choices.includes(value)) {
      throw new TypeError(
        `The default of ${what} must be one of its options, not ${bridge().inspect(value)}`,
      )
    }
    const number = this.#declare(label, options, {
      type: 'select',
      options: choices,
      default: value,
    })
    return new SelectControl(number, label, what, choices)
  }

  cueStack(stack: CueStack, options: CueStackControlOptions): void {
    if (!(stack instanceof OwnCueStack)) {
      throw new TypeError(
        `The cue stack on surface '${this.name}' must be one, not ${bridge().inspect(stack)}`,
      )
    }
    this.#declare(stack.name, options, { type: 'cueStack', stack: stack.name })
  }
}

function checkRange(range: unknown, what: string): [number, number] {
  const [min, max] = pair(range, `The range of ${what}`)
  checkNumber(min, `The lowest value of ${what}`)
  checkNumber(max, `The highest value of ${what}`)
  if (!Number.isFinite(min) || !Number.isFinite(max) || min >= max) {
    throw new RangeError(
      `The range of ${what} must go from a lower to a higher number, not from ${min} to ${max}`,
    )
  }
  return [min, max]
}

function checkDefault(value: number, [min, max]: readonly [number, number], what: string): void {
  checkNumber(value, `The default of ${what}`)
  if (value < min || value > max) {
    throw new RangeError(`The default of ${what} must be from ${min} to ${max}, not ${value}`)
  }
}

function checkStep(step: number | undefined, what: string): void {
  if (step === undefined) return
  checkNumber(step, `The step of ${what}`)
  if (!(step > 0) || step === Infinity) {
    throw new RangeError(`The step of ${what} must be more than 0, not ${step}`)
  }
}

function pair(value: unknown, what: string): [number, number] {
  if (!Array.isArray(value) || value.length !== 2) {
    throw new TypeError(
      `${what} must be two numbers, such as [1, 2], not ${bridge().inspect(value)}`,
    )
  }
  return value as [number, number]
}
