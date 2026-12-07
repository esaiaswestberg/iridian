import type { Owner, PlaybackCommand } from './bridge'

/** A cue, or something on the timeline, that is being recorded. */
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

  /** What sets what it sets, in a layer if it says which. */
  ownerIn(layer: string | undefined): Owner {
    if (layer === undefined) return this.owner
    throw new Error('A cue sets everything in the layer of its stack, so it cannot say which')
  }

  /** Whether values are recorded, and not left out. */
  takesValues(): boolean {
    return true
  }

  /** It releases a target. */
  release(target: number): void {
    this.releases.add(target)
  }

  /** It uses the value of a signal. */
  onRead(): void {}
}

let current: Recording | undefined

/** The cue that is being recorded, if any. */
export function recording(): Recording | undefined {
  return current
}

/** Records what a function does. */
export function record(to: Recording, run: () => unknown): void {
  during(to, run)
}

/** Does something that is not to be recorded. */
export function unrecorded<T>(run: () => T): T {
  return during(undefined, run)
}

function during<T>(to: Recording | undefined, run: () => T): T {
  const before = current
  current = to
  try {
    return run()
  } finally {
    current = before
  }
}

/** If a cue is being recorded, has it do something on GO and returns true. */
export function onGo(action: () => void): boolean {
  current?.actions.push(action)
  return current !== undefined
}
