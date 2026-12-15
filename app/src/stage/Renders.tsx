import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef } from 'react'
import { type Scene, useCore, useModels } from '../core'
import { loadStageSettings } from './settings'
import { type Capture, StageView } from './view'

/** What the core asks to be drawn, for AI assistants. Matches src-tauri/src/render.rs. */
interface RenderRequest extends Capture {
  id: number
  scene: Scene
}

/**
 * Draws pictures of the stage when the core asks for them, with a view of its own that is not on
 * screen, so that it does not matter whether the stage panel is open.
 */
export function Renders() {
  const project = useCore((core) => core.project?.path)
  const models = useModels()
  const holder = useRef<HTMLDivElement>(null)
  const view = useRef<{ view: StageView; scene: number }>(undefined)
  const latest = useRef({ project, models })

  useEffect(() => {
    latest.current = { project, models }
    view.current?.view.setModels(models)
  }, [project, models])

  useEffect(() => {
    // One at a time, as they share a view.
    let queue = Promise.resolve()
    const listening = listen<RenderRequest>('render', ({ payload }) => {
      queue = queue.then(() => draw(payload))
    })
    async function draw(request: RenderRequest) {
      const headers = { 'render-id': String(request.id) }
      try {
        const { project, models } = latest.current
        if (!view.current && holder.current) {
          const container = document.createElement('div')
          holder.current.append(container)
          const created = new StageView(container, false)
          created.setModels(models)
          view.current = { view: created, scene: -1 }
        }
        if (!view.current) throw new Error('There is nowhere to draw')
        const settings = project === undefined ? undefined : await loadStageSettings(project)
        if (settings) view.current.view.setSettings({ ...settings, plan: false })
        if (view.current.scene !== request.scene.id) {
          view.current.view.setScene(request.scene)
          view.current.scene = request.scene.id
        }
        const picture = await view.current.view.capture(request, settings?.cameras ?? [])
        await invoke('rendered', new Uint8Array(await picture.arrayBuffer()), { headers })
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error)
        await invoke('rendered', new TextEncoder().encode(message), {
          headers: { ...headers, 'render-error': '1' },
        })
      }
    }
    return () => {
      void listening.then((stop) => stop())
      view.current?.view.dispose()
      view.current = undefined
    }
  }, [])

  return <div ref={holder} className="stage-renders" aria-hidden />
}
