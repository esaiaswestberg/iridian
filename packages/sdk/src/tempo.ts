import { bridge, checkInteger, clamp, insideIridian, type TempoSource } from './bridge'
import { Callback, frameTime, now } from './callback'
import { isLoading, onFrame } from './frame'
import { type NumberInput, Parameter, TEMPO } from './parameter'
import { play } from './playback'
import { onGo, recording } from './recording'
import { declareTransport } from './transport'
import { Readable, type Signal, State } from './signal'

export type { TempoSource } from './bridge'

/** A beat of the music. */
export interface Beat {
  /** Which one it is in its bar, from 1. */
  readonly beat: number
  /** Which bar it is in, from 1. */
  readonly bar: number
  /** How much of the beat is over already, from 0 to 1. Frames are rarely exactly on it. */
  readonly phase: number
}

/** Ableton Link, which keeps the beat together with other apps on the network. */
export interface LinkTempo {
  /** How many other apps there are. */
  readonly peers: Signal<number>
  /**
   * How many beats there are in what all apps start at the same time. Defaults to a bar. Can only be
   * set while the code loads.
   */
  quantum: number
}

/** How fast the music is, in beats per minute, and where in it we are. */
export interface Tempo extends Signal<number> {
  /**
   * In beats per minute. Can be set to a signal or a function as well:
   *
   * ```ts
   * tempo.bpm = 128
   * tempo.bpm = speedFader
   * ```
   *
   * What the code sets while it loads is only used if it is not the same as before, so saving does not
   * undo a tempo that was tapped since.
   */
  get bpm(): number
  set bpm(bpm: NumberInput)
  /**
   * Where it comes from. Defaults to `'manual'`, which is what code sets and people tap. With
   * `'timeline'`, it is from `transport.tempoMap()`. With `'midi-clock'`, it is from a MIDI device.
   * With `'link'`, it is that of Ableton Link, which apps on the network share. With `'audio'`, it is
   * that of the music that Iridian plays or hears.
   *
   * If there is nothing from there, the tempo stays what it was, and can be set and tapped.
   */
  source: TempoSource
  /**
   * The MIDI device that `'midi-clock'` is from: a name from `inputs.midi` in `iridian.json`, or that
   * of the device itself. Any, if this is `undefined`. Can only be set while the code loads.
   */
  midiClockDevice: string | undefined
  /** Ableton Link, if that is the source. */
  readonly link: LinkTempo
  /** How many beats there have been. Carries on when the tempo changes. */
  readonly beat: number
  /** Defaults to 4. */
  beatsPerBar: number
  /** Says that there is a beat right now. From the second time, it sets the tempo as well. */
  tap(): void
  /** Calls a function on every beat. Returns a function that stops it. */
  onBeat(callback: (beat: Beat) => unknown): () => void
  /** Calls a function on the first beat of every bar. Returns a function that stops it. */
  onBar(callback: (beat: Beat) => unknown): () => void
}

// As in crates/iridian-engine/src/tempo.rs.
const SLOWEST = 1
const FASTEST = 999

const SOURCES: readonly TempoSource[] = ['manual', 'timeline', 'midi-clock', 'link', 'audio']

class OwnLink implements LinkTempo {
  readonly peers = new State(now().linkPeers)
  #quantum: number | undefined

  get quantum(): number {
    return this.#quantum ?? tempo.beatsPerBar
  }

  set quantum(quantum: number) {
    checkInteger(quantum, 'tempo.link.quantum', 1, 64)
    if (!isLoading() || recording()) {
      throw new Error('tempo.link.quantum can only be set while the code loads')
    }
    this.#quantum = quantum
    declareTransport({ linkQuantum: quantum })
  }
}

class OwnTempo extends Readable<number> implements Tempo {
  readonly link = new OwnLink()
  readonly #bpm = new State(now().bpm)
  /** Only kept up to date once someone has asked. */
  #beat: State<number> | undefined
  #beatsPerBar = 4
  /** The last beat and bar that functions were called for. */
  #last = Math.floor(now().beat)
  readonly #onBeat = new Set<Callback<[Beat]>>()
  readonly #onBar = new Set<Callback<[Beat]>>()
  #parameter: Parameter | undefined
  /** The number of the last command. */
  #told = 0
  #source: TempoSource = 'manual'
  #midiClockDevice: string | undefined
  /** The number of the last command that changes the source. */
  #sourceTold = 0

  constructor() {
    super()
    if (insideIridian) onFrame(() => this.#update())
  }

  override refresh(): void {
    this.version = this.#bpm.version
  }

  override latest(): number {
    return this.#bpm.latest()
  }

  get bpm(): number {
    return this.value
  }

  set bpm(input: NumberInput) {
    const fixed = typeof input === 'number'
    // Otherwise, it is as if it had only now been loaded like this.
    const cue = recording()
    if (cue && !fixed) {
      onGo(() => (this.bpm = input))
      return
    }
    if ((isLoading() && !cue) || !fixed) {
      if (this.#parameter) this.#parameter.set(input)
      else this.#parameter = new Parameter('The tempo', input, [SLOWEST, FASTEST], TEMPO)
    } else if (!cue) this.#parameter?.hold()
    if (!fixed) return
    const bpm = clamp(input, SLOWEST, FASTEST)
    if (Number.isNaN(bpm)) {
      throw new TypeError(`The tempo must be a number, not ${bridge().inspect(input)}`)
    }
    if (cue) {
      play({ type: 'bpm', bpm })
      return
    }
    if (!isLoading()) this.#told = play({ type: 'bpm', bpm })
    // If it has only been loaded again, it may have been tapped since.
    else if (Math.fround(bpm) === now().declaredBpm) return
    this.#bpm.value = bpm
  }

  get source(): TempoSource {
    return this.#source
  }

  set source(source: TempoSource) {
    if (!SOURCES.includes(source)) {
      const list = SOURCES.map((source) => `'${source}'`).join(', ')
      throw new TypeError(
        `The source of the tempo must be one of ${list}, not ${bridge().inspect(source)}`,
      )
    }
    if (recording() || !isLoading()) {
      const told = play({ type: 'tempoSource', source })
      if (recording()) return
      this.#sourceTold = told
    }
    this.#source = source
    if (isLoading()) declareTransport({ tempoSource: source })
  }

  get midiClockDevice(): string | undefined {
    return this.#midiClockDevice
  }

  set midiClockDevice(name: string | undefined) {
    if (name !== undefined && typeof name !== 'string') {
      throw new TypeError(
        `tempo.midiClockDevice must be the name of a device, not ${bridge().inspect(name)}`,
      )
    }
    if (!isLoading() || recording()) {
      throw new Error('tempo.midiClockDevice can only be set while the code loads')
    }
    this.#midiClockDevice = name
    declareTransport({ midiClockDevice: name ?? null })
  }

  get beat(): number {
    this.#beat ??= new State(now().beat)
    return this.#beat.value
  }

  get beatsPerBar(): number {
    return this.#beatsPerBar
  }

  set beatsPerBar(count: number) {
    checkInteger(count, 'The number of beats per bar', 1, 64)
    this.#beatsPerBar = count
    if (isLoading()) declareTransport({ beatsPerBar: count })
  }

  tap(): void {
    if (onGo(() => this.tap())) return
    this.#told = play({ type: 'tap', at: frameTime() })
  }

  onBeat(callback: (beat: Beat) => unknown): () => void {
    return add(this.#onBeat, new Callback(callback, 'an onBeat handler'))
  }

  onBar(callback: (beat: Beat) => unknown): () => void {
    return add(this.#onBar, new Callback(callback, 'an onBar handler'))
  }

  #update(): void {
    const { beat, bpm, applied, declaredBpm, tempoSource, linkPeers } = now()
    this.link.peers.put(linkPeers)
    if (applied >= this.#sourceTold) this.#source = tempoSource
    const parameter = this.#parameter && Math.fround(this.#parameter.value)
    // Until then, what the code has said is not in there.
    const isCurrent = applied >= this.#told && (!parameter || parameter === declaredBpm)
    if (isCurrent) this.#bpm.put(bpm)
    this.#beat?.put(beat)

    const whole = Math.floor(beat)
    const before = this.#last
    // A tap can take it back a little. Further than that, it has gone somewhere else.
    if (whole <= before && whole >= before - 1) return
    this.#last = whole
    const bar = Math.floor(whole / this.#beatsPerBar)
    const info: Beat = Object.freeze({
      beat: whole - bar * this.#beatsPerBar + 1,
      bar: bar + 1,
      phase: beat - whole,
    })
    for (const callback of [...this.#onBeat]) callback.run(() => [info])
    if (bar === Math.floor(before / this.#beatsPerBar)) return
    for (const callback of [...this.#onBar]) callback.run(() => [info])
  }
}

function add(callbacks: Set<Callback<[Beat]>>, callback: Callback<[Beat]>): () => void {
  callbacks.add(callback)
  return () => {
    if (callbacks.delete(callback)) callback.forget()
  }
}

/** How fast the music is. It starts at 120 beats per minute. */
export const tempo: Tempo = new OwnTempo()
