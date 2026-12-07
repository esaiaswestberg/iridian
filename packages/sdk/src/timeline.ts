import {
  bridge,
  type EventActions,
  insideIridian,
  type Owner,
  type PlaybackCommand,
} from './bridge'
import { Callback, now } from './callback'
import { OwnEffect } from './effect'
import { onFrame, onRecord } from './frame'
import { record, Recording, unrecorded } from './recording'
import { checkTime, type TimeInput } from './transport'

export interface AtOptions {
  /**
   * Whether it counts when the transport goes somewhere else without playing it. Defaults to `true`.
   */
  chase?: boolean
}

/** Finds out whether Iridian can do what a function does by itself. */
class Probe extends Recording {
  /** Whether there is more to it. */
  needsCode = false

  constructor() {
    super({ type: 'layer', name: 'base' })
  }

  override ownerIn(layer: string | undefined): Owner {
    return { type: 'layer', name: layer ?? 'base' }
  }

  override takesValues(): boolean {
    this.needsCode = true
    return false
  }

  override onRead(): void {
    this.needsCode = true
  }

  /** Runs a function, without any messages. */
  run(run: () => unknown): void {
    const { console } = globalThis
    const silent = () => {
      this.needsCode = true
    }
    globalThis.console = new Proxy(console, { get: () => silent })
    try {
      record(this, run)
    } finally {
      globalThis.console = console
    }
    if (this.actions.length > 0) this.needsCode = true
  }
}

/** What is set during a part of the timeline. It is set by an effect in each layer. */
class Range extends Recording {
  readonly #name: string
  /** The names of the effects, by those of the layers. */
  readonly effects = new Map<string, string>()

  constructor(name: string) {
    super({ type: 'layer', name: 'base' })
    this.#name = name
  }

  override ownerIn(layer = 'base'): Owner {
    let name = this.effects.get(layer)
    if (name === undefined) {
      name = `${this.#name} in ${layer}`
      this.effects.set(layer, name)
      declareEffect(name, layer)
    }
    return { type: 'effect', name }
  }

  override release(): void {
    throw new Error('between() releases what it sets by itself, and cannot release anything else')
  }
}

function declareEffect(name: string, layer: string): void {
  const { parameters } = unrecorded(() => new OwnEffect(name, { keepRunningOnReload: false }))
  bridge().declareEffect({
    name,
    layer,
    fadeIn: 0,
    fadeOut: 0,
    size: parameters.size.number,
    speed: parameters.speed.number,
    bpm: parameters.bpm.number,
    keep: false,
    hidden: true,
  })
}

/** What the code does, by the names of events. */
const callbacks = new Map<string, Callback<[]>>()

/** Finds out what each event does. */
const recorders: (() => void)[] = []

function declare(
  what: string,
  time: TimeInput,
  end: TimeInput | null,
  options: AtOptions | undefined,
): { name: string; set: (actions: EventActions) => void } {
  const { chase = true } = options ?? {}
  const times = [time, end].filter((time) => time !== null)
  const call = `${what}(${times.map((time) => bridge().inspect(time)).join(', ')})`
  // It should stay the same when the code changes.
  let name = call
  for (let i = 2; callbacks.has(name); i++) name = `${call} #${i}`
  const number = bridge().declareEvent({ name, time, end, chase })
  return { name, set: (actions) => bridge().setEvent(number, actions) }
}

/**
 * Has something happen at some point in time:
 *
 * ```ts
 * at('00:00:12:00', () => song.go())
 * at(30.5, () => wave.start())
 * ```
 *
 * It happens whenever the transport gets there. When the transport goes to some point after it instead,
 * cue stacks and effects are as if it had happened.
 *
 * The function is also called once when all of the code has run, to find out what it does. Nothing
 * happens then.
 *
 * @param time In seconds, or as timecode.
 */
export function at(time: TimeInput, action: () => void, options?: AtOptions): void {
  checkTime(time)
  const callback = new Callback<[]>(action, `at(${bridge().inspect(time)})`)
  const { name, set } = declare('at', time, null, options)
  callbacks.set(name, callback)
  recorders.push(() => {
    const probe = new Probe()
    probe.run(action)
    set({
      commands: probe.commands,
      endCommands: [],
      callsCode: probe.needsCode,
      onlyCode: probe.needsCode,
      effects: [],
    })
  })
}

/**
 * Sets values during a part of the timeline, and releases them when the transport leaves it:
 *
 * ```ts
 * between('00:01:00:00', '00:01:30:00', () => {
 *   strobes.strobe.set(10)
 * })
 * ```
 *
 * The function is called once, when all of the code has run. Effects that it starts stop at the end, and
 * everything else that it does happens at the start.
 *
 * @param from In seconds, or as timecode.
 * @param to Likewise. It is not active any more then.
 */
export function between(
  from: TimeInput,
  to: TimeInput,
  look: () => void,
  options?: AtOptions,
): void {
  checkTime(from)
  checkTime(to)
  if (typeof look !== 'function') {
    throw new TypeError(`between() needs a function, not ${bridge().inspect(look)}`)
  }
  const { name, set } = declare('between', from, to, options)
  const range = new Range(name)
  const run = () => {
    for (const action of range.actions) action()
  }
  callbacks.set(name, new Callback<[]>(run, name))
  recorders.push(() => {
    record(range, look)
    set({
      commands: range.commands,
      endCommands: range.commands.flatMap(stopped),
      callsCode: range.actions.length > 0,
      onlyCode: false,
      effects: [...range.effects.values()],
    })
  })
}

/** What to do at the end. */
function stopped(command: PlaybackCommand): PlaybackCommand[] {
  return command.type === 'startEffect' ? [{ type: 'stopEffect', name: command.name }] : []
}

let fired = now().transport.fired

function update(): void {
  const { transport } = now()
  const count = transport.fired - fired
  fired = transport.fired
  if (count <= 0) return
  for (const name of transport.recent.slice(-count)) callbacks.get(name)?.run(() => [])
}

if (insideIridian) {
  onRecord(() => {
    for (const run of recorders) run()
  })
  onFrame(update)
}
