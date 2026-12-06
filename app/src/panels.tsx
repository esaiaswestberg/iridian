import type { DockviewApi, IDockviewPanelProps } from 'dockview-react'

const titles = {
  surfaces: 'Surfaces',
  editor: 'Editor',
  stage: 'Stage',
  timeline: 'Timeline',
  programmer: 'Programmer',
  playback: 'Playback',
  'dmx-monitor': 'DMX monitor',
  outputs: 'Outputs & devices',
  log: 'Log',
  library: 'Library',
}

export type PanelId = keyof typeof titles

export const panels = Object.entries(titles) as [PanelId, string][]

function PlaceholderPanel({ api }: IDockviewPanelProps) {
  return <div className="placeholder">{api.title}</div>
}

export const panelComponents = { placeholder: PlaceholderPanel }

type Position = { referencePanel: PanelId; direction: 'within' | 'right' | 'below' }

function add(api: DockviewApi, id: PanelId, position?: Position) {
  api.addPanel({
    id,
    component: 'placeholder',
    title: titles[id],
    // A panel added as a tab stays behind the tab that is already showing.
    inactive: position?.direction === 'within',
    ...(position && { position }),
  })
}

/** Brings a panel to the front, reopening it if it was closed. */
export function showPanel(api: DockviewApi, id: PanelId) {
  const panel = api.getPanel(id)
  if (panel) panel.api.setActive()
  else add(api, id)
}

export function applyDefaultLayout(api: DockviewApi) {
  api.clear()
  add(api, 'surfaces')
  add(api, 'editor', { referencePanel: 'surfaces', direction: 'within' })
  add(api, 'stage', { referencePanel: 'surfaces', direction: 'right' })
  add(api, 'timeline', { referencePanel: 'surfaces', direction: 'below' })
  add(api, 'dmx-monitor', { referencePanel: 'timeline', direction: 'within' })
  add(api, 'log', { referencePanel: 'timeline', direction: 'within' })
  add(api, 'programmer', { referencePanel: 'stage', direction: 'below' })
  add(api, 'playback', { referencePanel: 'programmer', direction: 'within' })
  add(api, 'outputs', { referencePanel: 'programmer', direction: 'within' })
  add(api, 'library', { referencePanel: 'programmer', direction: 'within' })
}
