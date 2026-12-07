import { invoke } from '@tauri-apps/api/core'
import type { IDockviewPanelProps } from 'dockview-react'
import { useEffect, useRef, useState } from 'react'
import { useCore } from '../core'
import { onLocation, takeLocation } from './location'
import {
  attach,
  close,
  create,
  dismissError,
  openProject,
  overwrite,
  refresh,
  revert,
  save,
  setReadOnly,
  show,
  useWorkspace,
} from './workspace'

const REFRESH_INTERVAL_MS = 1000

export default function EditorPanel({ api }: IDockviewPanelProps) {
  const project = useCore((core) => core.project?.path)
  const locked = useCore((core) => core.lock.locked)
  // Whether the user wants to edit nevertheless, until Show Lock is turned off.
  const [editing, setEditing] = useState(false)
  if (editing && !locked) setEditing(false)
  const readOnly = locked && !editing
  const { tabs, active, error, files, errors } = useWorkspace()
  const element = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (project === undefined) return
    let cancelled = false
    const go = () => {
      const location = takeLocation()
      if (!location) return
      const { file, line, column } = location
      void show(file, {
        startLineNumber: line,
        startColumn: column,
        endLineNumber: line,
        endColumn: column,
      })
    }
    let stop = () => {}
    void openProject(project).then(() => {
      if (cancelled) return
      stop = onLocation(go)
      go()
    })
    const timer = setInterval(() => {
      if (api.isVisible && document.visibilityState === 'visible') void refresh()
    }, REFRESH_INTERVAL_MS)
    return () => {
      cancelled = true
      stop()
      clearInterval(timer)
    }
  }, [api, project])

  useEffect(() => setReadOnly(readOnly), [readOnly])

  useEffect(() => (element.current ? attach(element.current) : undefined), [])

  const tab = tabs.find((tab) => tab.path === active)
  return (
    <div
      className="editor"
      onKeyDown={(e) => {
        if (e.metaKey && e.key === 's') {
          e.preventDefault()
          if (active !== undefined) void save(active)
        }
      }}
    >
      <FileTree readOnly={readOnly} files={files} errors={errors} active={active} />
      <div className="editor-main">
        <div className="editor-tabs">
          <div className="editor-tab-list">
            {tabs.map((tab) => (
              <Tab key={tab.path} {...tab} active={tab.path === active} />
            ))}
          </div>
          {tab && (
            <>
              <button
                type="button"
                disabled={!tab.changed || readOnly}
                title="⌘S"
                onClick={() => void save(tab.path)}
              >
                Save
              </button>
              <button
                type="button"
                title="Open in another editor"
                onClick={() => void invoke('open_location', { file: tab.path, line: 1, column: 1 })}
              >
                ↗
              </button>
            </>
          )}
        </div>
        {readOnly && (
          <div className="editor-banner">
            <span>Show Lock is on.</span>
            <button type="button" onClick={() => setEditing(true)}>
              Edit anyway
            </button>
          </div>
        )}
        {error !== undefined && (
          <div className="editor-banner error" role="alert">
            <span>{error}</span>
            <button type="button" onClick={dismissError}>
              Dismiss
            </button>
          </div>
        )}
        {tab?.conflict && (
          <div className="editor-banner" role="alert">
            <span>This file was changed outside Iridian.</span>
            <button type="button" onClick={() => void revert(tab.path)}>
              Use that version
            </button>
            <button type="button" onClick={() => void overwrite(tab.path)}>
              Overwrite it
            </button>
          </div>
        )}
        <div ref={element} className="editor-code" hidden={!tab} />
        {!tab && <div className="placeholder">No file is open</div>}
      </div>
    </div>
  )
}

function name(path: string) {
  return path.slice(path.lastIndexOf('/') + 1)
}

interface TabProps {
  path: string
  changed: boolean
  active: boolean
}

function Tab({ path, changed, active }: TabProps) {
  const [asking, setAsking] = useState(false)
  if (asking) {
    return (
      <div className="editor-tab active">
        Discard changes?
        <button type="button" autoFocus onClick={() => close(path)}>
          Discard
        </button>
        <button type="button" onClick={() => setAsking(false)}>
          Keep
        </button>
      </div>
    )
  }
  return (
    <div className={active ? 'editor-tab active' : 'editor-tab'} title={path}>
      <button type="button" onClick={() => void show(path)}>
        {name(path)}
        {changed && <span aria-label="Not saved"> ●</span>}
      </button>
      <button
        type="button"
        aria-label={`Close ${name(path)}`}
        onClick={() => (changed ? setAsking(true) : close(path))}
      >
        ×
      </button>
    </div>
  )
}

interface FileTreeProps {
  readOnly: boolean
  files: string[]
  errors: ReadonlyMap<string, number>
  active: string | undefined
}

interface Folder {
  folders: Map<string, Folder>
  files: string[]
}

function toTree(files: string[]) {
  const root: Folder = { folders: new Map(), files: [] }
  for (const path of files) {
    let folder = root
    for (const part of path.split('/').slice(0, -1)) {
      let inner = folder.folders.get(part)
      if (!inner) folder.folders.set(part, (inner = { folders: new Map(), files: [] }))
      folder = inner
    }
    folder.files.push(path)
  }
  return root
}

function FileTree({ readOnly, files, errors, active }: FileTreeProps) {
  const [creating, setCreating] = useState(false)
  const contents = (folder: Folder) => (
    <ul>
      {[...folder.folders].map(([name, inner]) => (
        <li key={name}>
          <details open>
            <summary>{name}</summary>
            {contents(inner)}
          </details>
        </li>
      ))}
      {folder.files.map((path) => (
        <li key={path}>
          <button
            type="button"
            className={path === active ? 'active' : undefined}
            onClick={() => void show(path)}
          >
            {name(path)}
            {errors.has(path) && (
              <span className="error" title="Type errors">
                {errors.get(path)}
              </span>
            )}
          </button>
        </li>
      ))}
    </ul>
  )
  return (
    <nav className="editor-files" aria-label="Files">
      <header>
        Files
        <button
          type="button"
          aria-label="New file"
          disabled={readOnly}
          onClick={() => setCreating(true)}
        >
          +
        </button>
      </header>
      {creating && !readOnly && (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            setCreating(false)
            void create(new FormData(e.currentTarget).get('path') as string)
          }}
        >
          <input
            name="path"
            aria-label="Path of the new file"
            defaultValue="src/new.ts"
            autoFocus
            spellCheck={false}
            autoCorrect="off"
            onFocus={(e) => e.currentTarget.setSelectionRange(4, 7)}
            onBlur={() => setCreating(false)}
            onKeyDown={(e) => e.key === 'Escape' && setCreating(false)}
          />
        </form>
      )}
      {contents(toTree(files))}
    </nav>
  )
}
