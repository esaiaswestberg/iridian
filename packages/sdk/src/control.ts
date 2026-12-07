import {
  bridge,
  checkNumber,
  clamp,
  type ControlInput,
  type ControlValue,
  type LightColor,
  type Point,
} from './bridge'
import { Callback } from './callback'
import { Color, color, type ColorInput } from './color'
import { type Effect, OwnEffect } from './effect'
import { isLoading } from './frame'
import { later, onInput } from './input'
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

/** Something that can be pressed and let go of. */
export interface Pressable {
  readonly label: string
  /** Calls a function when the button is pressed. Returns a function that stops it. */
  onPress(callback: () => unknown): () => void
  /** Calls a function when the button is let go of. Returns a function that stops it. */
  onRelease(callback: () => unknown): () => void
  /** Presses it, as if by hand. */
  press(): void
  /** Lets go of it. */
  release(): void
  /**
   * Has the button start and stop an effect. With `flash`, it runs while the button is held. A `toggle`
   * also shows whether it is running, and a `trigger` starts it or stops it.
   */
  bind(effect: Effect): void
}

/** A button that is on or off. */
export interface Button extends Control<boolean>, Pressable {}

/** A button that only makes things happen when it is pressed. */
export type TriggerButton = Pressable

/** A place on an area. */
export interface XYValue {
  readonly x: number
  readonly y: number
}

/** An area with a point that can be moved. */
export interface XY extends Control<XYValue> {
  /** The lowest and the highest values. */
  readonly range: {
    readonly x: readonly [number, number]
    readonly y: readonly [number, number]
  }
}

/** Colours to choose from. */
export type ColorPicker = Control<Color, ColorInput>

/** A few options to choose from. */
export interface Select<T extends string> extends Control<T> {
  readonly options: readonly T[]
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
    onControl(number, (input) => this.receive(input))
  }

  protected receive(input: ControlInput): void {
    if (input.type === 'set') this.put(this.decode(input.value))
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
    super(number, label, what, bridge().controlValue(number) as number)
    this.range = range
    this.step = step
  }

  /** Moves it as if by hand, to a place in its range from 0 to 1. Must have a range. */
  move(level: number): void {
    const [min, max] = this.range ?? [0, 1]
    const value = min + (max - min) * level
    const step = this.step
    // Without what is left over from calculating with fractions.
    const stepped = step
      ? Number((min + Math.round((value - min) / step) * step).toPrecision(12))
      : value
    this.put(clamp(stepped, min, max))
  }

  /** Turns it as if by hand, by a number of steps. */
  turn(steps: number): void {
    const [min, max] = this.range ?? [0, 1]
    const step = this.step ?? (max - min) / 100
    this.put(this.accept(Number((this.latest() + steps * step).toPrecision(12))))
  }

  /** Its place in its range, from 0 to 1. */
  level(): number {
    const [min, max] = this.range ?? [0, 1]
    return clamp((this.latest() - min) / (max - min), 0, 1)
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
    return value as number
  }
}

/** The handlers of something that can be pressed. Those for presses receive `Args`. */
export class Presses<Args extends unknown[] = []> {
  readonly #press = new Set<Callback<Args>>()
  readonly #release = new Set<Callback<[]>>()

  onPress(handler: (...args: Args) => unknown): () => void {
    return add(this.#press, new Callback(handler, 'an onPress handler'))
  }

  onRelease(handler: () => unknown): () => void {
    return add(this.#release, new Callback(handler, 'an onRelease handler'))
  }

  press(...args: Args): void {
    for (const callback of this.#press) later(() => callback.run(() => args))
  }

  release(): void {
    for (const callback of this.#release) later(() => callback.run(() => []))
  }
}

/** Returns a function that removes it again. */
function add<Args extends unknown[]>(
  callbacks: Set<Callback<Args>>,
  callback: Callback<Args>,
): () => void {
  callbacks.add(callback)
  return () => {
    if (callbacks.delete(callback)) callback.forget()
  }
}

/** A button that is on or off. */
export class SwitchButton extends ValueControl<boolean> implements Button {
  readonly #presses = new Presses()
  readonly #mode: 'flash' | 'toggle'

  constructor(number: number, label: string, what: string, mode: 'flash' | 'toggle') {
    super(number, label, what, bridge().controlValue(number) as boolean)
    this.#mode = mode
  }

  protected override receive(input: ControlInput): void {
    if (input.type === 'press') this.#change(input.pressed)
    else super.receive(input)
  }

  #change(pressed: boolean): void {
    if (this.#mode === 'flash') this.value = pressed
    else if (pressed) this.value = !this.latest()
    if (pressed) this.#presses.press()
    else this.#presses.release()
  }

  press(): void {
    this.#change(true)
  }

  release(): void {
    this.#change(false)
  }

  onPress(callback: () => unknown): () => void {
    return this.#presses.onPress(callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.onRelease(callback)
  }

  bind(effect: Effect): void {
    const own = ownEffect(effect)
    const follows = this.#mode === 'toggle'
    // What was running still is, while buttons may have been restored from the last time.
    if (follows && own.known) this.value = own.running
    else if (isLoading() && this.latest()) own.start()
    this.onChange((on) => {
      if (on === own.running) return
      if (on) own.start()
      else own.stop()
    })
    if (follows) {
      own.state.onChange((running) => {
        this.value = running
      })
    }
  }

  protected override accept(value: boolean): boolean {
    if (typeof value !== 'boolean') {
      throw new TypeError(
        `The value of ${this.what} must be true or false, not ${bridge().inspect(value)}`,
      )
    }
    return value
  }

  protected override encode(value: boolean): ControlValue {
    return value
  }

  protected override decode(value: ControlValue): boolean {
    return value as boolean
  }
}

function ownEffect(effect: Effect): OwnEffect {
  if (effect instanceof OwnEffect) return effect
  throw new TypeError(`bind() needs an effect, not ${bridge().inspect(effect)}`)
}

/** A button without a value. */
export class EventButton implements TriggerButton {
  readonly label: string
  readonly #presses = new Presses()

  constructor(number: number, label: string) {
    this.label = label
    onControl(number, (input) => {
      if (input.type !== 'press') return
      if (input.pressed) this.press()
      else this.release()
    })
  }

  press(): void {
    this.#presses.press()
  }

  release(): void {
    this.#presses.release()
  }

  bind(effect: Effect): void {
    const own = ownEffect(effect)
    this.onPress(() => {
      own.toggle()
    })
  }

  onPress(callback: () => unknown): () => void {
    return this.#presses.onPress(callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.onRelease(callback)
  }
}

export class XYControl extends ValueControl<XYValue> implements XY {
  readonly range: XY['range']

  constructor(number: number, label: string, what: string, range: XY['range']) {
    super(number, label, what, Object.freeze({ ...(bridge().controlValue(number) as Point) }))
    this.range = range
  }

  protected override same(a: XYValue, b: XYValue): boolean {
    return a.x === b.x && a.y === b.y
  }

  protected override accept(value: XYValue): XYValue {
    if (typeof value !== 'object' || value === null) {
      throw new TypeError(
        `The value of ${this.what} must be like { x: 0, y: 0 }, not ${bridge().inspect(value)}`,
      )
    }
    checkNumber(value.x, `The x of ${this.what}`)
    checkNumber(value.y, `The y of ${this.what}`)
    const { x, y } = this.range
    return Object.freeze({ x: clamp(value.x, ...x), y: clamp(value.y, ...y) })
  }

  protected override encode(value: XYValue): ControlValue {
    return value
  }

  protected override decode(value: ControlValue): XYValue {
    return Object.freeze({ ...(value as Point) })
  }
}

export class ColorControl extends ValueControl<Color, ColorInput> implements ColorPicker {
  constructor(number: number, label: string, what: string) {
    super(number, label, what, toColor(bridge().controlValue(number)))
  }

  protected override same(a: Color, b: Color): boolean {
    return (
      a.red === b.red &&
      a.green === b.green &&
      a.blue === b.blue &&
      JSON.stringify(a.emitters) === JSON.stringify(b.emitters)
    )
  }

  protected override accept(value: ColorInput): Color {
    return color(value)
  }

  protected override encode(value: Color): ControlValue {
    return fromColor(value)
  }

  protected override decode(value: ControlValue): Color {
    return toColor(value)
  }
}

export function fromColor({ red, green, blue, emitters }: Color): LightColor {
  return { red, green, blue, emitters: emitters }
}

function toColor(value: ControlValue | undefined): Color {
  const { red, green, blue, emitters } = value as LightColor
  return new Color(red, green, blue, emitters ?? {})
}

export class SelectControl<T extends string> extends ValueControl<T> implements Select<T> {
  readonly options: readonly T[]

  constructor(number: number, label: string, what: string, options: readonly T[]) {
    super(number, label, what, bridge().controlValue(number) as T)
    this.options = options
  }

  protected override accept(value: T): T {
    if (!this.options.includes(value)) {
      throw new TypeError(
        `The value of ${this.what} must be one of its options, not ${bridge().inspect(value)}`,
      )
    }
    return value
  }

  protected override encode(value: T): ControlValue {
    return value
  }

  protected override decode(value: ControlValue): T {
    return value as T
  }
}
