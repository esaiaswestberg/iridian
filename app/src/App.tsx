import {
  type DockviewApi,
  DockviewReact,
  type SerializedDockview,
  themeAbyss,
} from 'dockview-react'
import { Suspense, lazy, useEffect, useLayoutEffect, useState } from 'react'
import { useCore } from './core'
import { onShowEditor } from './editor/location'
import { autosaveLayout, restoreLayout } from './layout'
import { applyDefaultLayout, focusPanel, panelComponents, panels, showPanel } from './panels'
import { PanelMenu } from './PanelMenu'
import { PanicControls } from './PanicControls'
import { RecoveryBanner } from './Recovery'
import { Settings } from './Settings'
import { LockBanner, LockButton } from './ShowLock'
import { StatusBar } from './StatusBar'
import { UpdateBanner } from './Update'
import { Welcome } from './Welcome'

// With three.js, which is large, so later.
const Renders = lazy(() => import('./stage/Renders').then(({ Renders }) => ({ default: Renders })))

export function App({ savedLayout }: { savedLayout: SerializedDockview | null }) {
  const [api, setApi] = useState<DockviewApi>()
  const project = useCore((core) => core.project)

  const theme = useCore((core) => core.settings.theme)
  useLayoutEffect(() => {
    document.documentElement.dataset['theme'] = theme
  }, [theme])

  useEffect(() => {
    if (!api) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return
      const panel = /^[1-9]$/.test(e.key) ? panels[Number(e.key) - 1] : undefined
      if (!panel || document.querySelector('dialog[open]')) return
      e.preventDefault()
      focusPanel(api, panel[0])
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [api])

  return (
    <div className="app">
      <header className="toolbar">
        {api && <PanelMenu api={api} onReset={() => applyDefaultLayout(api)} />}
        {project && (
          <>
            <span className="project" title={project.path}>
              {project.name}
            </span>
            <LockButton />
            <PanicControls />
          </>
        )}
      </header>
      {project && (
        <Suspense fallback={null}>
          <Renders />
        </Suspense>
      )}
      <RecoveryBanner />
      <UpdateBanner />
      <LockBanner />
      <main className="dock">
        <DockviewReact
          theme={themeAbyss}
          components={panelComponents}
          onReady={({ api }) => {
            restoreLayout(api, savedLayout)
            autosaveLayout(api)
            onShowEditor(() => showPanel(api, 'editor'))
            setApi(api)
          }}
        />
        {!project && <Welcome />}
      </main>
      <StatusBar api={api} />
      <Settings />
    </div>
  )
}
