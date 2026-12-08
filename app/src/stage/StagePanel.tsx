import type { IDockviewPanelProps } from 'dockview-react'
import { useCallback, useEffect, useId, useState } from 'react'
import { createPortal } from 'react-dom'
import { useCore, useScene } from '../core'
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
      <span className="spacer" />
      <label>
        <input
          type="checkbox"
          checked={settings.labels}
          onChange={(e) => onChange({ labels: e.target.checked })}
        />{' '}
        Labels
      </label>
    </div>
  )
}

/** The places to look from that were saved. */
function Cameras(props: {
  view: StageView
  cameras: SavedCamera[]
  onChange: (cameras: SavedCamera[]) => void
}) {
  const { view, cameras, onChange } = props
  const id = useId()
  const [name, setName] = useState('')
  const save = () => {
    const chosen = name.trim() || `Camera ${cameras.length + 1}`
    const others = cameras.filter((camera) => camera.name !== chosen)
    onChange([...others, { name: chosen, ...view.pose }])
    setName('')
  }
  return (
    <>
      <button type="button" className="stage-cameras-button" popoverTarget={id}>
        Cameras
      </button>
      {/* Focusing something in a panel can make dockview move it, which would close the menu. */}
      {createPortal(
        <div id={id} className="menu stage-cameras" popover="auto">
          {cameras.map((camera) => (
            <div key={camera.name} className="stage-camera">
              <button
                type="button"
                popoverTarget={id}
                popoverTargetAction="hide"
                onClick={() => {
                  view.pose = camera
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
        </div>,
        document.body,
      )}
    </>
  )
}
