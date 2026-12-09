import type { DockviewApi, IDockviewPanelProps } from 'dockview-react'
import { type ComponentType, lazy, Suspense } from 'react'
import { DmxMonitor } from './DmxMonitor'
import { FixturesPanel } from './FixturesPanel'
import { LibraryPanel } from './LibraryPanel'
import { LogPanel } from './LogPanel'
import { OutputsPanel } from './OutputsPanel'
import { PlaybackPanel } from './PlaybackPanel'
import { ProgrammerPanel } from './ProgrammerPanel'
import { RdmPanel } from './RdmPanel'
import { SurfacesPanel } from './SurfacesPanel'
import { TimelinePanel } from './TimelinePanel'

const titles = {
  surfaces: 'Surfaces',
  editor: 'Editor',
  stage: 'Stage',
  timeline: 'Timeline',
  programmer: 'Programmer',
  playback: 'Playback',
  fixtures: 'Fixtures',
  'dmx-monitor': 'DMX monitor',
  outputs: 'Outputs & devices',
  rdm: 'RDM',
  log: 'Log',
  library: 'Library',
}

export type PanelId = keyof typeof titles

export const panels = Object.entries(titles) as [PanelId, string][]

// They are large.
const EditorPanel = lazy(() => import('./editor/EditorPanel'))
const StagePanel = lazy(() => import('./stage/StagePanel'))

const contents: Partial<Record<string, ComponentType<IDockviewPanelProps>>> = {
  surfaces: SurfacesPanel,
  editor: EditorPanel,
  stage: StagePanel,
  'dmx-monitor': DmxMonitor,
  fixtures: FixturesPanel,
  playback: PlaybackPanel,
  timeline: TimelinePanel,
  programmer: ProgrammerPanel,
  outputs: OutputsPanel,
  rdm: RdmPanel,
  log: LogPanel,
  library: LibraryPanel,
}

function Panel(props: IDockviewPanelProps) {
  const { api } = props
  const Content = contents[api.id]
  if (!Content) return <div className="placeholder">{api.title}</div>
  return (
    <Suspense>
      <Content {...props} />
    </Suspense>
  )
}

// Layouts saved by early versions say `placeholder`.
export const panelComponents = { panel: Panel, placeholder: Panel }

type Position = { referencePanel: PanelId; direction: 'within' | 'right' | 'below' }

function add(api: DockviewApi, id: PanelId, position?: Position) {
  api.addPanel({
    id,
    component: 'panel',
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

const FOCUSABLE =
  '.monaco-editor :is(textarea, .native-edit-context), button:not(:disabled), input, select, [tabindex="0"]'

/** Shows a panel, and has the keyboard operate it. */
export function focusPanel(api: DockviewApi, id: PanelId) {
  showPanel(api, id)
  // It may not be there before the next frame.
  requestAnimationFrame(() => {
    const content = api.getPanel(id)?.view.content.element
    const main = content?.querySelector<HTMLElement>('.monaco-editor, .playback, .surface')
    const found = (main ?? content)?.querySelector<HTMLElement>(FOCUSABLE)
    found?.focus()
  })
}

export function applyDefaultLayout(api: DockviewApi) {
  api.clear()
  add(api, 'surfaces')
  add(api, 'editor', { referencePanel: 'surfaces', direction: 'within' })
  add(api, 'stage', { referencePanel: 'surfaces', direction: 'right' })
  add(api, 'timeline', { referencePanel: 'surfaces', direction: 'below' })
  add(api, 'fixtures', { referencePanel: 'timeline', direction: 'within' })
  add(api, 'dmx-monitor', { referencePanel: 'timeline', direction: 'within' })
  add(api, 'log', { referencePanel: 'timeline', direction: 'within' })
  add(api, 'programmer', { referencePanel: 'stage', direction: 'below' })
  add(api, 'playback', { referencePanel: 'programmer', direction: 'within' })
  add(api, 'outputs', { referencePanel: 'programmer', direction: 'within' })
  add(api, 'rdm', { referencePanel: 'programmer', direction: 'within' })
  add(api, 'library', { referencePanel: 'programmer', direction: 'within' })
}
