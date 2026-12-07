import type { Owner, PlaybackCommand } from './bridge'

/** A cue that is being recorded. */
export class Recording {
  readonly owner: Owner
  /** The targets that it releases. */
  readonly releases = new Set<number>()
  /** What Iridian does on GO. */
  readonly commands: PlaybackCommand[] = []
  /** What the code does on GO. */
  readonly actions: (() => void)[] = []

  constructor(owner: Owner) {
    this.owner = owner
  }
}

let current: Recording | undefined

/** The cue that is being recorded, if any. */
export function recording(): Recording | undefined {
  return current
}

/** Records what a function does. */
export function record(to: Recording, run: () => unknown): void {
  current = to
  try {
    run()
  } finally {
    current = undefined
  }
}

/** If a cue is being recorded, has it do something on GO and returns true. */
export function onGo(action: () => void): boolean {
  current?.actions.push(action)
  return current !== undefined
}
