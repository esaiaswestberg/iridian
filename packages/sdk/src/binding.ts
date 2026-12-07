import { bridge } from './bridge'
import { frameTime } from './callback'
import { EventButton, NumberControl, SwitchButton } from './control'
import { onFrameEnd } from './frame'

/** How a device is told about the control that it operates. */
export interface Feedback {
  /** Whether it can be told anything now. */
  ready(): boolean
  /** What to send for the place of a fader, from 0 to 1, or for whether a button is on. */
  encode(value: number | boolean): number
  send(value: number): void
}

/** While a fader is moved by hand, for this many seconds, its motor is left alone. */
const HAND_TIME = 0.2

/** Those that tell devices about controls. */
const withFeedback = new Set<Binding>()

onFrameEnd(() => {
  for (const binding of withFeedback) binding.sendFeedback()
})

/** Has a device operate a control. */
export class Binding {
  readonly #control: NumberControl | SwitchButton | EventButton
  readonly #feedback: Feedback | undefined
  /** Whether a button is held. */
  #held = false
  /** When a fader was last moved by hand. */
  #moved = -Infinity
  /** What the device shows. Nothing if that is not known. */
  #shown: number | undefined

  /**
   * @param relative Whether it is turned, and not moved to some place.
   * @param known What was received while other code was running. See `receive`.
   */
  constructor(
    control: unknown,
    feedback: Feedback | undefined,
    known: { level: number; pressed: boolean } | undefined,
    relative = false,
  ) {
    const isNumber = control instanceof NumberControl
    if (!isNumber && !(control instanceof SwitchButton) && !(control instanceof EventButton)) {
      throw new TypeError(
        `bind() needs a fader, an encoder or a button, not ${bridge().inspect(control)}`,
      )
    }
    if (relative && !isNumber) {
      throw new TypeError(`'${control.label}' is a button, so it cannot be turned`)
    }
    if (isNumber && !control.range && (!relative || feedback)) {
      throw new TypeError(
        relative
          ? `'${control.label}' has no range, so there is no feedback for it`
          : `bind() needs an encoder that has a range, or { relative }, and '${control.label}' has none`,
      )
    }
    this.#control = control
    this.#feedback = feedback
    if (known && !relative) this.know(known.level, known.pressed)
    if (feedback) withFeedback.add(this)
  }

  /** Whether it presses something, instead of moving it. */
  get isButton(): boolean {
    return !(this.#control instanceof NumberControl)
  }

  /**
   * @param level How far a fader was moved, from 0 to 1.
   * @param pressed Whether a button was pressed.
   */
  receive(level: number, pressed: boolean): void {
    const control = this.#control
    if (control instanceof NumberControl) {
      control.move(level)
      this.#shown = this.#feedback?.encode(level)
      this.#moved = frameTime()
      return
    }
    // Devices often change the light themselves.
    this.#shown = undefined
    if (pressed === this.#held) return
    this.#held = pressed
    if (pressed) control.press()
    else control.release()
  }

  /** It is turned by a number of steps. */
  turn(steps: number): void {
    if (this.#control instanceof NumberControl) this.#control.turn(steps)
  }

  /** Other code has received this. */
  know(level: number, pressed: boolean): void {
    this.#held = pressed
    if (!this.isButton) this.#shown = this.#feedback?.encode(level)
  }

  letGo(): void {
    if (this.isButton && this.#held) this.receive(0, false)
  }

  /** It is over. */
  end(): void {
    withFeedback.delete(this)
    this.letGo()
  }

  /** The device may show anything. */
  refreshFeedback(): void {
    this.#shown = undefined
  }

  sendFeedback(): void {
    if (!this.#feedback?.ready()) return
    const control = this.#control
    if (control instanceof EventButton || frameTime() - this.#moved < HAND_TIME) return
    const value = this.#feedback.encode(
      control instanceof SwitchButton ? control.latest() : control.level(),
    )
    if (value === this.#shown) return
    this.#shown = value
    this.#feedback.send(value)
  }
}
