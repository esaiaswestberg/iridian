import { bridge } from './bridge'
import { checkLoading, checkTime, type TimeInput } from './transport'

export interface TrackOptions {
  /** Where on the timeline it starts. Defaults to 0. */
  readonly start?: TimeInput | undefined
  /**
   * The name of the audio device to play it with, such as `'MacBook Pro Speakers'`. Defaults to the
   * one that is chosen in the system settings. All tracks have to be played with the same one.
   */
  readonly output?: string | undefined
}

/** An audio file on the timeline. */
export interface Track {
  /** Its path, from the project. */
  readonly file: string
  /** Where on the timeline it starts. */
  readonly start: TimeInput
}

/**
 * Puts an audio file on the timeline. It can be a WAV, AIFF, MP3 or FLAC file.
 *
 * ```ts
 * track('assets/song1.wav', { start: '00:01:00:00' })
 * transport.source = 'audio'
 * ```
 *
 * It is played if the transport gets its time from audio.
 */
export function track(file: string, { start = 0, output }: TrackOptions = {}): Track {
  if (typeof file !== 'string' || file === '') {
    throw new TypeError(`A track must be the path of an audio file, not ${bridge().inspect(file)}`)
  }
  checkTime(start)
  if (output !== undefined && typeof output !== 'string') {
    throw new TypeError(
      `The output of a track must be the name of an audio device, not ${bridge().inspect(output)}`,
    )
  }
  checkLoading('Tracks')
  bridge().declareTrack({ file, start, output: output ?? null })
  return { file, start }
}
