import { bridge } from './bridge'

export interface OutputControl {
  /**
   * Turns blackout on, which sends zeros on all outputs, or off.
   *
   * @param on Defaults to `true`.
   */
  blackout(on?: boolean): void
}

/** Controls what is sent to the lights as a whole. */
export const output: OutputControl = {
  blackout(on = true) {
    bridge().command({ type: 'blackout', on })
  },
}
