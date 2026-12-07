import { bridge, checkNumber, clamp, type ControlInput, type ControlValue } from './bridge'
import { onInput } from './input'
import { State, type WritableSignal } from './signal'

/** Something on a surface that has a value. */
export interface Control<T, In = T> extends WritableSignal<T> {
  readonly label: string
  /** Changes when the control is moved. Code can change it, too. */
  get value(): T
  set value(value: In)
}

/** A slider. */
export interface Fader extends Control<number> {
  /** The lowest and the highest value. */
  readonly range: readonly [number, number]
}

/** A knob that can be turned. */
export interface Encoder extends Control<number> {
  /** The lowest and the highest value. `null` if it can be turned forever. */
  readonly range: readonly [number, number] | null
}

/** By their numbers. */
const controls = new Map<number, (input: ControlInput) => void>()

onInput('control', ({ control, input }) => controls.get(control)?.(input))

/** Has a function called with what is done to a control. */
export function onControl(control: number, receive: (input: ControlInput) => void): void {
  controls.set(control, receive)
}

/** A control that has a value. */
export abstract class ValueControl<T, In = T> extends State<T> implements Control<T, In> {
  readonly label: string
  /** For error messages. */
  protected readonly what: string
  protected readonly number: number

  constructor(number: number, label: string, what: string, initial: T) {
    super(initial)
    this.number = number
    this.label = label
    this.what = what
    onControl(number, (input) => {
      if (input.type === 'set') this.put(this.decode(input.value))
    })
  }

  /** The value that it has if it is set to one. Throws if that is wrong. */
  protected abstract accept(value: In): T
  protected abstract encode(value: T): ControlValue
  protected abstract decode(value: ControlValue): T

  override get value(): T {
    return this.read()
  }

  override set value(value: In) {
    this.write(this.accept(value))
  }

  override put(value: T): void {
    const before = this.latest()
    super.put(value)
    if (this.latest() !== before) bridge().setControl(this.number, this.encode(value))
  }
}

/** A fader or an encoder. */
export class NumberControl extends ValueControl<number> {
  readonly range: readonly [number, number] | null
  readonly step: number | null

  constructor(
    number: number,
    label: string,
    what: string,
    range: readonly [number, number] | null,
    step: number | null,
  ) {
    super(number, label, what, bridge().controlValue(number))
    this.range = range
    this.step = step
  }

  protected override accept(value: number): number {
    checkNumber(value, `The value of ${this.what}`)
    const [min, max] = this.range ?? [-Number.MAX_VALUE, Number.MAX_VALUE]
    return clamp(value, min, max)
  }

  protected override encode(value: number): ControlValue {
    return value
  }

  protected override decode(value: ControlValue): number {
    return value
  }
}
