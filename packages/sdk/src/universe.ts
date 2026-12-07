import { frameTime } from './callback'
import { bridge, checkInteger, checkNumber, clamp, type Target } from './bridge'
import { assign, Source } from './frame'
import { onGo } from './recording'
import type { Signal } from './signal'

/** One DMX channel, without any knowledge of what it does. */
export interface RawChannel {
  /** Sets the channel's value, from 0 to 255, to that of a signal, or to what a function returns in every frame. */
  set(value: number | Signal<number> | ((frame: { readonly time: number }) => number)): void
}

export interface Universe {
  /** A channel of this universe, from 1 to 512. */
  channel(number: number): RawChannel
}

/**
 * A universe, for writing to its channels directly:
 *
 * ```ts
 * universe(1).channel(100).set(128)
 * ```
 */
export function universe(number: number): Universe {
  checkInteger(number, 'A universe', 1, 0xffff_ffff)
  return {
    channel(channel) {
      checkInteger(channel, 'A channel', 1, 512)
      return rawChannel({ type: 'universeChannel', universe: number, channel })
    },
  }
}

export function rawChannel(channel: Target): RawChannel {
  const target = bridge().target(channel)
  const write = (value: number) => {
    checkNumber(value, 'A channel value')
    bridge().setValue(target, clamp(value, 0, 255))
  }
  return {
    set(value) {
      if (onGo(() => this.set(value))) return
      assign(target, new Source(value), write, () => ({ time: frameTime() }))
    },
  }
}
