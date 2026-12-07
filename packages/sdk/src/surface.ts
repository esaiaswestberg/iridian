import { bridge, checkInteger, type ControlDeclaration, type ControlKind } from './bridge'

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
export interface CommonOptions extends Placement {
  id?: string
  key?: string
  persist?: boolean
}

class SurfaceWithControls implements Surface {
  readonly name: string
  readonly #number: number

  constructor(name: string, number: number) {
    this.name = name
    this.#number = number
  }

  /** Returns a number that stands for the control. */
  #declare(label: string, options: CommonOptions, kind: ControlKind): number {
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
}

function pair(value: unknown, what: string): [number, number] {
  if (!Array.isArray(value) || value.length !== 2) {
    throw new TypeError(
      `${what} must be two numbers, such as [1, 2], not ${bridge().inspect(value)}`,
    )
  }
  return value as [number, number]
}
