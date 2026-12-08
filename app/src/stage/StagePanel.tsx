import type { IDockviewPanelProps } from 'dockview-react'
import { type ReactNode, useCallback, useEffect, useId, useState } from 'react'
import { createPortal } from 'react-dom'
import { type StageModel, useCore, useModels, useScene } from '../core'
import { type SavedCamera, type StageSettings, useStageSettings } from './settings'
import { type Preset, StageView } from './view'

export default function StagePanel({ api }: IDockviewPanelProps) {
  const project = useCore((core) => core.project?.path)
  if (project === undefined) return <div className="placeholder">Stage</div>
  // Another project is looked at from somewhere else.
  return <Stage key={project} api={api} project={project} />
}

function Stage({ api, project }: { api: IDockviewPanelProps['api']; project: string }) {
  const scene = useScene()
  const models = useModels()
  const [settings, changeSettings] = useStageSettings(project)
  const [view, setView] = useState<StageView>()
  const [error, setError] = useState<string>()

  const attach = useCallback((container: HTMLDivElement) => {
    let view: StageView
    try {
      view = new StageView(container)
    } catch (error) {
      setError(error instanceof Error ? error.message : String(error))
      return
    }
    setView(view)
    return () => view.dispose()
  }, [])

  useEffect(() => view?.setScene(scene), [view, scene])
  useEffect(() => view?.setModels(models), [view, models])
  useEffect(() => view?.setSettings(settings), [view, settings])
  useEffect(() => {
    view?.setVisible(api.isVisible)
    const listener = api.onDidVisibilityChange(({ isVisible }) => view?.setVisible(isVisible))
    return () => listener.dispose()
  }, [api, view])

  if (error !== undefined) {
    return <div className="placeholder">The stage cannot be shown: {error}</div>
  }
  return (
    <div className="stage">
      {view && <Toolbar view={view} settings={settings} onChange={changeSettings} />}
      <div ref={attach} className="stage-view" />
      <ModelProblems models={models} />
    </div>
  )
}

/** Says which models are not there, and why. */
function ModelProblems({ models }: { models: StageModel[] }) {
  const failed = models.filter(({ error }) => error !== null)
  const loading = models.some(({ number, error }) => number === null && error === null)
  if (failed.length === 0 && !loading) return null
  return (
    <div className="stage-notes">
      {loading && <div>Loading models…</div>}
      {failed.map(({ file, error }) => (
        <div key={file} className="error">
          The model {file} cannot be shown: {error}
        </div>
      ))}
    </div>
  )
}

const presets: [Preset, string][] = [
  ['front', 'Front'],
  ['top', 'Top'],
  ['side', 'Side'],
]

function Toolbar(props: {
  view: StageView
  settings: StageSettings
  onChange: (some: Partial<StageSettings>) => void
}) {
  const { view, settings, onChange } = props
  return (
    <div className="log-controls stage-controls">
      <div className="stage-modes" role="group" aria-label="Kind of view">
        <button
          type="button"
          aria-pressed={!settings.plan}
          onClick={() => onChange({ plan: false })}
        >
          3D
        </button>
        <button type="button" aria-pressed={settings.plan} onClick={() => onChange({ plan: true })}>
          Plan
        </button>
      </div>
      {settings.plan ? (
        <button type="button" onClick={() => view.showAll()}>
          Show all
        </button>
      ) : (
        <>
          {presets.map(([preset, title]) => (
            <button key={preset} type="button" onClick={() => view.lookFrom(preset)}>
              {title}
            </button>
          ))}
          <Cameras
            view={view}
            cameras={settings.cameras}
            onChange={(cameras) => onChange({ cameras })}
          />
        </>
      )}
      <Options settings={settings} onChange={onChange} />
      <span className="spacer" />
      {settings.statistics && <Statistics view={view} />}
    </div>
  )
}

/** A button that shows a menu below it. */
function Menu({ title, children }: { title: string; children: ReactNode }) {
  const id = useId()
  const anchorName = `--${id.replaceAll(/[^\w]/g, '')}`
  return (
    <>
      <button type="button" style={{ anchorName }} popoverTarget={id}>
        {title}
      </button>
      {/* Focusing something in a panel can make dockview move it, which would close the menu. */}
      {createPortal(
        <div
          id={id}
          className="menu stage-menu"
          style={{ positionAnchor: anchorName }}
          popover="auto"
        >
          {children}
        </div>,
        document.body,
      )}
    </>
  )
}

/** What is to be seen. */
function Options(props: {
  settings: StageSettings
  onChange: (some: Partial<StageSettings>) => void
}) {
  const { settings, onChange } = props
  const flag = (name: 'labels' | 'addresses' | 'beams' | 'statistics', title: string) => (
    <label>
      <input
        type="checkbox"
        checked={settings[name]}
        onChange={(e) => onChange({ [name]: e.target.checked })}
      />{' '}
      {title}
    </label>
  )
  return (
    <Menu title="View">
      <div className="stage-options">
        {flag('labels', 'Labels')}
        {settings.plan && flag('addresses', 'Addresses')}
        {flag('beams', 'Beams')}
        <label title="How much there is in the air, besides that of hazers">
          Haze{' '}
          <input
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={settings.haze}
            disabled={!settings.beams}
            onChange={(e) => onChange({ haze: e.target.valueAsNumber })}
          />
        </label>
        {flag('statistics', 'Statistics')}
      </div>
    </Menu>
  )
}

/** Says how fast the stage is drawn. */
function Statistics({ view }: { view: StageView }) {
  const [{ average, worst, width, height }, setStatistics] = useState(view.statistics)
  useEffect(() => {
    const timer = setInterval(() => setStatistics(view.statistics), 500)
    return () => clearInterval(timer)
  }, [view])
  const speed =
    average > 0
      ? `${(1000 / average).toFixed(0)} fps, ${average.toFixed(1)} ms, worst ${worst.toFixed(0)} ms, `
      : ''
  return (
    <span className="hint">
      {speed}
      {width} × {height}
    </span>
  )
}

/** The places to look from that were saved. */
function Cameras(props: {
  view: StageView
  cameras: SavedCamera[]
  onChange: (cameras: SavedCamera[]) => void
}) {
  const { view, cameras, onChange } = props
  const [name, setName] = useState('')
  const save = () => {
    const chosen = name.trim() || `Camera ${cameras.length + 1}`
    const others = cameras.filter((camera) => camera.name !== chosen)
    onChange([...others, { name: chosen, ...view.pose }])
    setName('')
  }
  return (
    <Menu title="Cameras">
      {cameras.map((camera) => (
        <div key={camera.name} className="stage-camera">
          <button
            type="button"
            onClick={(e) => {
              view.pose = camera
              e.currentTarget.closest<HTMLElement>('[popover]')?.hidePopover()
            }}
          >
            {camera.name}
          </button>
          <button
            type="button"
            aria-label={`Delete ${camera.name}`}
            onClick={() => onChange(cameras.filter((other) => other !== camera))}
          >
            ×
          </button>
        </div>
      ))}
      {cameras.length > 0 && <hr />}
      <form
        className="stage-camera"
        onSubmit={(e) => {
          e.preventDefault()
          save()
        }}
      >
        <input
          type="text"
          aria-label="Name of the camera"
          placeholder="Name"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <button type="submit">Save this view</button>
      </form>
    </Menu>
  )
}
