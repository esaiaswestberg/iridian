import type { DockviewApi } from 'dockview-react'
import { panels, showPanel } from './panels'

export function PanelMenu({ api, onReset }: { api: DockviewApi; onReset: () => void }) {
  return (
    <>
      <button type="button" popoverTarget="panel-menu">
        Panels
      </button>
      <div id="panel-menu" className="menu" popover="auto">
        {panels.map(([id, title], i) => (
          <button
            key={id}
            type="button"
            popoverTarget="panel-menu"
            onClick={() => showPanel(api, id)}
          >
            {title}
            {i < 9 && <kbd>⌘{i + 1}</kbd>}
          </button>
        ))}
        <hr />
        <button type="button" popoverTarget="panel-menu" onClick={onReset}>
          Reset layout
        </button>
      </div>
    </>
  )
}
