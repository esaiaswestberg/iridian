import { bridge, type Input } from './bridge'
import { onFrame } from './frame'

type InputOf<T extends Input['type']> = Extract<Input, { type: T }>

const receivers = new Map<string, (input: never) => void>()

/** Has a function called with every input of a type. It must not call the project's code. */
export function onInput<T extends Input['type']>(
  type: T,
  receive: (input: InputOf<T>) => void,
): void {
  receivers.set(type, receive)
}

/** What is to be done once all inputs are in. */
const events: (() => void)[] = []

/** Calls the project's code in this frame, but only once all inputs are in. */
export function later(event: () => void): void {
  events.push(event)
}

onFrame(() => {
  for (const input of bridge().takeInputs()) receivers.get(input.type)?.(input as never)
  // One at a time, as each may be interrupted.
  for (let event = events.shift(); event; event = events.shift()) event()
})
