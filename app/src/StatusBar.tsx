import type { DockviewApi } from 'dockview-react'
import {
  type ClockSource,
  type CoreState,
  setAiIntegration,
  type Transport,
  useCore,
  usePlayback,
} from './core'
import { showPanel } from './panels'

/** See docs/architecture/app.md for what else it will show. */
export function StatusBar({ api }: { api: DockviewApi | undefined }) {
  const engine = useCore((core) => core.engine)
  const script = useCore((core) => core.script)
  const locked = useCore((core) => core.lock.locked)
  const bpm = usePlayback((playback) => playback.bpm)
  const transport = usePlayback((playback) => playback.transport)
  const programmed = usePlayback((playback) => playback.programmer.length)
  const outputs = useCore((core) => core.outputs.list)
  const aiConnected = useCore((core) => core.ai.connected)
  if (!api || !engine || !script) return <footer className="status-bar" />

  return (
    <footer className="status-bar">
      <span className={locked ? 'warning' : undefined}>{locked ? 'Show Lock' : 'Programming'}</span>
      <span title={engineDetails(engine)}>
        Engine{' '}
        <span className="status-value">
          {engine.fps ?? '–'} fps, {engine.late} late, {milliseconds(engine.work.average)}
        </span>
      </span>
      <TransportStatus transport={transport} />
      <span>
        Tempo <span className="status-value">{bpm.toFixed(1)} BPM</span>
      </span>
      {programmed > 0 && (
        <button type="button" className="warning" onClick={() => showPanel(api, 'programmer')}>
          Programmer: {programmed} set by hand
        </button>
      )}
      <button type="button" onClick={() => showPanel(api, 'log')}>
        Script <ScriptStatus script={script} />
        {script.typeErrors > 0 && (
          <span className="warning">
            , {script.typeErrors} type {script.typeErrors === 1 ? 'error' : 'errors'}
          </span>
        )}
      </button>
      {aiConnected && (
        <button
          type="button"
          className="warning"
          title="An AI assistant is connected. Click to turn AI integration off, which disconnects it."
          onClick={() => void setAiIntegration(false)}
        >
          AI connected ✕
        </button>
      )}
      <button type="button" className="leds" onClick={() => showPanel(api, 'outputs')}>
        Outputs
        {outputs.length === 0 && <span className="status-value">none</span>}
        {outputs.map((output, i) => (
          <span
            key={i}
            className={`led ${output.state}`}
            role="img"
            aria-label={`${output.name}: ${output.state}`}
            title={`${output.name}: ${output.error ?? output.state}`}
          />
        ))}
      </button>
    </footer>
  )
}

const SOURCES: Record<ClockSource, string> = {
  internal: 'Internal',
  audio: 'Audio',
  mtc: 'MTC',
  ltc: 'LTC',
  'artnet-tc': 'Art-Net',
}

function TransportStatus({ transport }: { transport: Transport }) {
  const { source, timecode, playing, signal } = transport
  const external = source !== 'internal' && source !== 'audio'
  const state = !external
    ? playing
      ? 'Playing'
      : 'Paused'
    : { none: 'No timecode', present: 'Following timecode', freewheel: 'Freewheeling' }[signal]
  return (
    <span title={state}>
      {SOURCES[source]}{' '}
      <span className={external && signal !== 'present' ? 'warning' : 'status-value'}>
        {timecode}
      </span>
    </span>
  )
}

function ScriptStatus({ script }: { script: NonNullable<CoreState['script']> }) {
  switch (script.state) {
    case 'loading':
      return <span className="status-value">loading…</span>
    case 'failed':
      return (
        <span className="error">
          {script.loadTime === null ? 'failed' : 'failed, last good version running'}
        </span>
      )
    case 'stopped':
      return <span className="error">stopped, holding the last values</span>
    case 'running':
      return (
        <span className="status-value">
          {(script.frameTime / 10).toFixed(1)} ms/frame, loaded in {script.loadTime} ms
        </span>
      )
  }
}

/** From tenths of a millisecond. */
function milliseconds(tenths: number) {
  return `${(tenths / 10).toFixed(1)} ms`
}

/** Since the project was opened. */
function engineDetails(engine: NonNullable<CoreState['engine']>) {
  const { average, p99, worst, period } = engine.work
  const headroom = period > 0 ? Math.round((1 - p99 / period) * 100) : 0
  return [
    `A frame takes ${milliseconds(average)} on average, ${milliseconds(p99)} for 99 in 100, and at most ${milliseconds(worst)}.`,
    `There are ${milliseconds(period)} for each, so ${headroom} % is left.`,
    `${engine.late} frames were late or skipped.`,
  ].join('\n')
}
