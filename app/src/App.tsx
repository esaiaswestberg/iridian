import {
  type DockviewApi,
  DockviewReact,
  type SerializedDockview,
  themeAbyss,
} from 'dockview-react'
import { useState } from 'react'
import { useCore } from './core'
import { onShowEditor } from './editor/location'
import { autosaveLayout, restoreLayout } from './layout'
import { applyDefaultLayout, panelComponents, showPanel } from './panels'
import { PanelMenu } from './PanelMenu'
import { PanicControls } from './PanicControls'
import { RecoveryBanner } from './Recovery'
import { Settings } from './Settings'
import { LockBanner, LockButton } from './ShowLock'
import { StatusBar } from './StatusBar'
import { Welcome } from './Welcome'

export function App({ savedLayout }: { savedLayout: SerializedDockview | null }) {
  const [api, setApi] = useState<DockviewApi>()
  const project = useCore((core) => core.project)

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
      <RecoveryBanner />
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
