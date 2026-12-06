import {
  type DockviewApi,
  DockviewReact,
  type SerializedDockview,
  themeAbyss,
} from 'dockview-react'
import { useState } from 'react'
import { autosaveLayout, restoreLayout } from './layout'
import { applyDefaultLayout, panelComponents } from './panels'
import { PanelMenu } from './PanelMenu'
import { StatusBar } from './StatusBar'

export function App({ savedLayout }: { savedLayout: SerializedDockview | null }) {
  const [api, setApi] = useState<DockviewApi>()

  return (
    <div className="app">
      <header className="toolbar">
        {api && <PanelMenu api={api} onReset={() => applyDefaultLayout(api)} />}
      </header>
      <main className="dock">
        <DockviewReact
          theme={themeAbyss}
          components={panelComponents}
          onReady={({ api }) => {
            restoreLayout(api, savedLayout)
            autosaveLayout(api)
            setApi(api)
          }}
        />
      </main>
      <StatusBar />
    </div>
  )
}
