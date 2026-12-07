import type { AnyFixture } from './fixture'

/** All fixtures, in the order in which they were added. */
const all: AnyFixture[] = []
const listeners: (() => void)[] = []

export const rig: readonly AnyFixture[] = all

export function addToRig(fixture: AnyFixture): void {
  all.push(fixture)
  for (const listener of listeners) listener()
}

/** Calls a function whenever a fixture has been added. */
export function onFixtureAdded(listener: () => void): void {
  listeners.push(listener)
}
