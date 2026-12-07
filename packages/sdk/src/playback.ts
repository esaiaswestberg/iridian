import { bridge, type Owner, type PlaybackCommand } from './bridge'
import { now } from './callback'

let last = 0

/**
 * Tells Iridian to do something that it does by itself. Returns a number that goes up every time, to
 * compare with that of the last command that was followed.
 */
export function play(command: PlaybackCommand): number {
  bridge().command({ type: 'playback', seq: ++last, command })
  return last
}

/** Whether effects are running or fading out, by their names. */
export const runningEffects = new Map<string, () => boolean>()

/** Whether what is set for something can be seen. Otherwise, there is no need to compute it. */
export function isActive(owner: Owner): boolean {
  return owner.type === 'layer' || (runningEffects.get(owner.name)?.() ?? true)
}

/** The time and the beat for something, at its own speed. */
export function clockOf(owner: Owner): { time: number; beat: number } {
  const moment = now()
  if (owner.type === 'layer') return moment
  return moment.effects.find(({ name }) => name === owner.name) ?? moment
}
