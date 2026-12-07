import { bridge, type PlaybackCommand } from './bridge'

let last = 0

/**
 * Tells Iridian to do something that it does by itself. Returns a number that goes up every time, to
 * compare with that of the last command that was followed.
 */
export function play(command: PlaybackCommand): number {
  bridge().command({ type: 'playback', seq: ++last, command })
  return last
}
