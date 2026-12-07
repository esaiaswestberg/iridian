import { bridge } from './bridge'
import { GRAND_MASTER, type NumberInput, Parameter } from './parameter'
import { onGo } from './recording'

export interface OutputControl {
  /**
   * Turns blackout on, which sends zeros on all outputs, or off.
   *
   * @param on Defaults to `true`.
   */
  blackout(on?: boolean): void
  /**
   * Dims everything, from 0 to 1. Can be set to a signal or a function as well:
   *
   * ```ts
   * output.grandMaster = master
   * ```
   */
  get grandMaster(): number
  set grandMaster(level: NumberInput)
}

let grandMaster: Parameter | undefined

/** Controls what is sent to the lights as a whole. */
export const output: OutputControl = {
  blackout(on = true) {
    if (onGo(() => this.blackout(on))) return
    bridge().command({ type: 'blackout', on })
  },
  get grandMaster(): number {
    return grandMaster?.value ?? 1
  },
  set grandMaster(level: NumberInput) {
    if (grandMaster) grandMaster.set(level)
    else grandMaster = new Parameter('The grand master', level, [0, 1], GRAND_MASTER)
  },
}
