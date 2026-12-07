import { bridge, checkNumber, clamp, type ControlInput, type ControlValue } from './bridge'
import { Callback } from './callback'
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
}

/** A button that is on or off. */
export interface Button extends Control<boolean>, Pressable {}

/** A button that only makes things happen when it is pressed. */
export type TriggerButton = Pressable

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

/** The handlers of a button. */
class Presses {
  readonly #press = new Set<Callback<[]>>()
  readonly #release = new Set<Callback<[]>>()

  on(event: 'press' | 'release', handler: () => unknown): () => void {
    const callbacks = event === 'press' ? this.#press : this.#release
    const callback = new Callback(
      handler,
      event === 'press' ? 'an onPress handler' : 'an onRelease handler',
    )
    callbacks.add(callback)
    return () => {
      if (callbacks.delete(callback)) callback.forget()
    }
  }

  fire(event: 'press' | 'release'): void {
    for (const callback of event === 'press' ? this.#press : this.#release) {
      later(() => callback.run(() => []))
    }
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
    this.#presses.fire(pressed ? 'press' : 'release')
  }

  press(): void {
    this.#change(true)
  }

  release(): void {
    this.#change(false)
  }

  onPress(callback: () => unknown): () => void {
    return this.#presses.on('press', callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.on('release', callback)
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
    this.#presses.fire('press')
  }

  release(): void {
    this.#presses.fire('release')
  }

  onPress(callback: () => unknown): () => void {
    return this.#presses.on('press', callback)
  }

  onRelease(callback: () => unknown): () => void {
    return this.#presses.on('release', callback)
  }
}
