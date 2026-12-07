import { bridge, type Owner, type PlaybackCommand } from './bridge'
import { now } from './callback'
import { recording } from './recording'

let last = 0

/**
 * Tells Iridian to do something that it does by itself. Returns a number that goes up every time, to
 * compare with that of the last command that was followed.
 */
export function play(command: PlaybackCommand): number {
  const cue = recording()
  if (cue) {
    cue.commands.push(command)
    return 0
  }
  bridge().command({ type: 'playback', seq: ++last, command })
  return last
}

/** Whether effects are running or fading out, by their names. */
export const runningEffects = new Map<string, () => boolean>()

/** Whether what is set for something can be seen. Otherwise, there is no need to compute it. */
export function isActive(owner: Owner): boolean {
  switch (owner.type) {
    case 'layer':
      return true
    case 'effect':
      return runningEffects.get(owner.name)?.() ?? true
    case 'cue': {
      const stack = now().stacks.find(({ name }) => name === owner.stack)
      return stack?.used.includes(owner.cue) ?? false
    }
  }
}

/** The time and the beat for something, at its own speed. */
export function clockOf(owner: Owner): { time: number; beat: number } {
  const moment = now()
  if (owner.type !== 'effect') return moment
  return moment.effects.find(({ name }) => name === owner.name) ?? moment
}
