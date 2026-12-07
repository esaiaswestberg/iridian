import type { DockviewApi } from 'dockview-react'
import { type CoreState, useCore, usePlayback } from './core'
import { showPanel } from './panels'

/** See docs/architecture/app.md for what else it will show. */
export function StatusBar({ api }: { api: DockviewApi | undefined }) {
  const engine = useCore((core) => core.engine)
  const script = useCore((core) => core.script)
  const locked = useCore((core) => core.lock.locked)
  const bpm = usePlayback((playback) => playback.bpm)
  const programmed = usePlayback((playback) => playback.programmer.length)
  const outputs = useCore((core) => core.outputs.list)
  if (!api || !engine || !script) return <footer className="status-bar" />

  return (
    <footer className="status-bar">
      <span className={locked ? 'warning' : undefined}>{locked ? 'Show Lock' : 'Programming'}</span>
      <span title="Frames that were late or skipped since the project was opened">
        Engine{' '}
        <span className="status-value">
          {engine.fps ?? '–'} fps, {engine.late} late
        </span>
      </span>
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
