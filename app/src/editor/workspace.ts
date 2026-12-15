// The files of the project that are open in the editor. They outlive the panel.

import { invoke } from '@tauri-apps/api/core'
import { useSyncExternalStore } from 'react'
import type { Location } from '../core'
import { LanguageServer } from './languageServer'
import { languages, monaco } from './monaco'
import { capabilities, registerProviders, showDiagnostics } from './providers'

const DIAGNOSTICS_DELAY_MS = 200
const DRAFTS_DELAY_MS = 300
const RESTART_DELAY_MS = 2000
const LAYOUT_DELAY_MS = 50
const DRAFTS = 'iridian-drafts:'

interface ProjectFiles {
  files: { path: string; modified: number }[]
  typeErrors: { message: string; location: Location | null }[]
}

interface Doc {
  path: string
  model: monaco.editor.ITextModel
  /** The text of the file. */
  disk: string
  /** The version of the model that is the same as the file. */
  savedVersion: number
  /** Whether somebody else has changed the file, too. */
  conflict: boolean
  view: monaco.editor.ICodeEditorViewState | null
}

interface Workspace {
  project: string
  files: string[]
  /** How many type errors each file has. */
  errors: ReadonlyMap<string, number>
  tabs: { path: string; changed: boolean; conflict: boolean }[]
  active: string | undefined
  /** What went wrong last. */
  error: string | undefined
}

const none: Workspace = {
  project: '',
  files: [],
  errors: new Map(),
  tabs: [],
  active: undefined,
  error: undefined,
}

let workspace = none
/** Those that Monaco knows, which can be more than there are tabs. */
const docs = new Map<string, Doc>()
/** When each file was changed. Nothing until that is known. */
let modified: Map<string, number> | undefined
let server: LanguageServer | undefined
/** Whether nothing may be changed. */
let locked = false
/** The editor, while there is one. */
let editor: monaco.editor.IStandaloneCodeEditor | undefined
const listeners = new Set<() => void>()

function update(changes: Partial<Workspace>) {
  workspace = { ...workspace, ...changes }
  for (const listener of listeners) listener()
}

/** Shows again which files are changed. */
function updateTabs(paths = workspace.tabs.map((tab) => tab.path)) {
  const tabs = paths.flatMap((path) => {
    const doc = docs.get(path)
    return doc ? [{ path, changed: isChanged(doc), conflict: doc.conflict }] : []
  })
  if (JSON.stringify(tabs) !== JSON.stringify(workspace.tabs)) update({ tabs })
  reportUnsaved()
}

/** What the core was told last. */
let reportedUnsaved = ''

/** Tells the core which files have changes that are not saved, so that AI assistants leave them. */
function reportUnsaved() {
  const { project } = workspace
  if (project === '') return
  const files = [...docs.values()].filter(isChanged).map((doc) => doc.path)
  files.sort()
  const key = JSON.stringify([project, files])
  if (key === reportedUnsaved) return
  reportedUnsaved = key
  void invoke('set_unsaved_files', { project, files }).catch(() => {
    reportedUnsaved = ''
  })
}

export function useWorkspace() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => workspace,
  )
}

function fail(error: unknown) {
  update({ error: String(error) })
}

export function dismissError() {
  update({ error: undefined })
}

function isChanged(doc: Doc) {
  return doc.model.getAlternativeVersionId() !== doc.savedVersion
}

function toUri(path: string) {
  return monaco.Uri.file(`${workspace.project}/${path}`)
}

/** The path in the project, if it is inside. */
function toPath(uri: monaco.Uri) {
  const start = `${workspace.project}/`
  return uri.scheme === 'file' && uri.path.startsWith(start)
    ? uri.path.slice(start.length)
    : undefined
}

/** Switches to a project, if it is another one than before. */
export async function openProject(project: string) {
  if (workspace.project === project) return
  saveDrafts()
  server?.stop()
  editor?.setModel(null)
  for (const doc of docs.values()) doc.model.dispose()
  docs.clear()
  modified = undefined
  workspace = { ...none, project }
  startServer()
  await refresh()
  await restoreDrafts()
  if (workspace.project !== project || workspace.active !== undefined) return
  if (workspace.files.includes('src/main.ts')) await show('src/main.ts')
}

function startServer() {
  const { project } = workspace
  const started = new LanguageServer(project, () => {
    setTimeout(() => {
      if (server === started) startServer()
    }, RESTART_DELAY_MS)
  })
  server = started
  const uri = monaco.Uri.file(project).toString()
  started
    .request('initialize', {
      processId: null,
      rootUri: uri,
      workspaceFolders: [{ uri, name: 'show' }],
      capabilities,
    })
    .then(() => {
      if (server !== started) return
      started.notify('initialized', {})
      for (const doc of docs.values()) tellOpened(doc.model)
      checkSoon()
    })
    .catch((error: unknown) => console.error('The language server does not work:', error))
}

function isKnown(model: monaco.editor.ITextModel) {
  return languages.includes(model.getLanguageId())
}

function tellOpened(model: monaco.editor.ITextModel) {
  if (!isKnown(model)) return
  server?.notify('textDocument/didOpen', {
    textDocument: {
      uri: model.uri.toString(),
      languageId: model.getLanguageId(),
      version: model.getVersionId(),
      text: model.getValue(),
    },
  })
}

let checkTimer: ReturnType<typeof setTimeout> | undefined

/** Shows the errors of all files that are open. */
function checkSoon() {
  clearTimeout(checkTimer)
  checkTimer = setTimeout(() => {
    for (const { model } of docs.values()) {
      if (server && isKnown(model)) showDiagnostics(server, model).catch(() => {})
    }
  }, DIAGNOSTICS_DELAY_MS)
}

/** Makes a file known to Monaco. */
async function load(path: string): Promise<Doc> {
  const known = docs.get(path)
  if (known) return known
  const { project } = workspace
  const disk = await invoke<string>('read_file', { project, file: path })
  if (workspace.project !== project) throw new Error('Another project was opened')
  return docs.get(path) ?? add(path, disk)
}

function add(path: string, disk: string) {
  const model = monaco.editor.createModel(disk, undefined, toUri(path))
  const savedVersion = model.getAlternativeVersionId()
  const doc: Doc = { path, model, disk, savedVersion, conflict: false, view: null }
  docs.set(path, doc)
  model.onDidChangeContent(() => {
    if (isKnown(model)) {
      server?.notify('textDocument/didChange', {
        textDocument: { uri: model.uri.toString(), version: model.getVersionId() },
        contentChanges: [{ text: model.getValue() }],
      })
    }
    checkSoon()
    saveDraftsSoon()
    updateTabs()
  })
  model.onWillDispose(() => {
    if (isKnown(model)) {
      server?.notify('textDocument/didClose', { textDocument: { uri: model.uri.toString() } })
    }
  })
  tellOpened(model)
  checkSoon()
  return doc
}

/** Whether a file can only be read. */
function isReadOnly(path: string) {
  return locked || path.startsWith('.') || path.includes('node_modules/')
}

/** Shows a file in the editor, at a place if one is given. */
export async function show(path: string, range?: monaco.IRange) {
  try {
    await load(path)
  } catch (error) {
    fail(error)
    return
  }
  const paths = workspace.tabs.map((tab) => tab.path)
  updateTabs(paths.includes(path) ? paths : [...paths, path])
  activate(path)
  if (range) {
    // The panel may have only just come to the front, and needs its size.
    await new Promise((resolve) => setTimeout(resolve, LAYOUT_DELAY_MS))
    if (!editor || workspace.active !== path) return
    editor.layout()
    editor.setSelection(range)
    editor.revealRangeInCenter(range)
    editor.focus()
  }
}

/** Remembers where the user is in the file. */
function saveView() {
  const doc = workspace.active === undefined ? undefined : docs.get(workspace.active)
  if (editor && doc && editor.getModel() === doc.model) doc.view = editor.saveViewState()
}

function activate(path: string | undefined) {
  saveView()
  if (workspace.active !== path) update({ active: path })
  const doc = path === undefined ? undefined : docs.get(path)
  if (!editor || editor.getModel() === (doc?.model ?? null)) return
  editor.setModel(doc?.model ?? null)
  editor.updateOptions({ readOnly: path !== undefined && isReadOnly(path) })
  if (doc?.view) editor.restoreViewState(doc.view)
}

/** Has the file that is active shown in an editor. Returns a function that ends it. */
export function attach(element: HTMLElement) {
  const created = monaco.editor.create(element, {
    model: null,
    theme: 'iridian',
    automaticLayout: true,
    fixedOverflowWidgets: true,
    fontSize: 13,
    minimap: { enabled: false },
    scrollBeyondLastLine: false,
    tabSize: 2,
    wordBasedSuggestions: 'off',
  })
  editor = created
  activate(workspace.active)
  return () => {
    saveView()
    if (editor === created) editor = undefined
    created.dispose()
  }
}

/** Keeps files from being changed, or no longer. */
export function setReadOnly(readOnly: boolean) {
  locked = readOnly
  const path = workspace.active
  if (path !== undefined) editor?.updateOptions({ readOnly: isReadOnly(path) })
}

/** Closes a tab. Changes that are not saved are lost. */
export function close(path: string) {
  const paths = workspace.tabs.map((tab) => tab.path)
  const at = paths.indexOf(path)
  const rest = paths.filter((other) => other !== path)
  if (workspace.active === path) activate(rest[Math.min(at, rest.length - 1)])
  docs.get(path)?.model.dispose()
  docs.delete(path)
  updateTabs(rest)
  saveDrafts()
  reportUnsaved()
}

export async function save(path: string) {
  const doc = docs.get(path)
  if (!doc || isReadOnly(path)) return
  const { project } = workspace
  const text = doc.model.getValue(undefined, true)
  const version = doc.model.getAlternativeVersionId()
  try {
    const result = await invoke<'saved' | 'conflict'>('write_file', {
      project,
      file: path,
      before: doc.disk,
      text,
    })
    doc.conflict = result === 'conflict'
    if (result === 'saved') {
      doc.disk = text
      doc.savedVersion = version
    }
    updateTabs()
    saveDrafts()
    await refresh()
  } catch (error) {
    fail(error)
  }
}

/** Saves a file that somebody else has changed, too. */
export async function overwrite(path: string) {
  const doc = docs.get(path)
  if (!doc) return
  try {
    doc.disk = await invoke<string>('read_file', { project: workspace.project, file: path })
  } catch {
    // It was deleted, so it is created again.
  }
  await save(path)
}

/** Replaces the text by that of the file. It can be undone. */
export async function revert(path: string) {
  const doc = docs.get(path)
  if (!doc) return
  try {
    const disk = await invoke<string>('read_file', { project: workspace.project, file: path })
    replace(doc, disk)
  } catch (error) {
    fail(error)
  }
}

function replace(doc: Doc, disk: string) {
  const { model } = doc
  if (model.getValue(undefined, true) !== disk) edit(model, disk)
  doc.disk = disk
  doc.conflict = false
  doc.savedVersion = model.getAlternativeVersionId()
  updateTabs()
  saveDrafts()
}

function edit(model: monaco.editor.ITextModel, text: string) {
  model.pushStackElement()
  model.pushEditOperations([], [{ range: model.getFullModelRange(), text }], () => null)
  model.pushStackElement()
}

/** Creates an empty file and shows it. */
export async function create(path: string) {
  try {
    const result = await invoke<'saved' | 'conflict'>('write_file', {
      project: workspace.project,
      file: path,
      before: null,
      text: '',
    })
    if (result === 'conflict') throw new Error(`There is already a file ${path}`)
    await refresh()
    await show(path)
    editor?.focus()
  } catch (error) {
    fail(error)
  }
}

/** Finds out which files there are and which ones somebody has changed. */
export async function refresh() {
  const { project } = workspace
  let listed: ProjectFiles
  try {
    listed = await invoke<ProjectFiles>('project_files', { project })
  } catch {
    // Another project is being opened.
    return
  }
  if (workspace.project !== project) return
  const files = listed.files.map((file) => file.path)
  const errors = new Map<string, number>()
  for (const { location } of listed.typeErrors) {
    if (location) errors.set(location.file, (errors.get(location.file) ?? 0) + 1)
  }
  const same =
    JSON.stringify([files, [...errors]]) ===
    JSON.stringify([workspace.files, [...workspace.errors]])
  if (!same) update({ files, errors })

  const before = modified
  modified = new Map(listed.files.map((file) => [file.path, file.modified]))
  if (!before) return
  const created = files.filter((path) => !before.has(path))
  const deleted = [...before.keys()].filter((path) => !modified?.has(path))
  const changed = listed.files.filter(
    (file) => before.has(file.path) && before.get(file.path) !== file.modified,
  )
  const changes = [
    ...created.map((path) => ({ uri: toUri(path).toString(), type: 1 })),
    ...changed.map(({ path }) => ({ uri: toUri(path).toString(), type: 2 })),
    ...deleted.map((path) => ({ uri: toUri(path).toString(), type: 3 })),
  ]
  if (changes.length === 0) return
  server?.notify('workspace/didChangeWatchedFiles', { changes })
  for (const path of [...created, ...changed.map((file) => file.path)]) await reread(path)
  for (const path of deleted) {
    const doc = docs.get(path)
    if (doc && !isChanged(doc)) close(path)
  }
  checkSoon()
}

async function reread(path: string) {
  const doc = docs.get(path)
  if (!doc) return
  const { project } = workspace
  const disk = await invoke<string>('read_file', { project, file: path }).catch(() => undefined)
  if (disk === undefined || docs.get(path) !== doc || disk === doc.disk) return
  if (isChanged(doc) && disk !== doc.model.getValue(undefined, true)) {
    doc.conflict = true
    updateTabs()
  } else {
    replace(doc, disk)
  }
}

type Drafts = Record<string, { disk: string; text: string }>

let draftsTimer: ReturnType<typeof setTimeout> | undefined

function saveDraftsSoon() {
  clearTimeout(draftsTimer)
  draftsTimer = setTimeout(saveDrafts, DRAFTS_DELAY_MS)
}

/** Keeps changes that are not saved in case that the project or the app is closed. */
function saveDrafts() {
  clearTimeout(draftsTimer)
  if (workspace.project === '') return
  const drafts: Drafts = {}
  for (const doc of docs.values()) {
    if (isChanged(doc)) {
      drafts[doc.path] = { disk: doc.disk, text: doc.model.getValue(undefined, true) }
    }
  }
  const key = DRAFTS + workspace.project
  if (Object.keys(drafts).length === 0) localStorage.removeItem(key)
  else localStorage.setItem(key, JSON.stringify(drafts))
}

async function restoreDrafts() {
  const { project } = workspace
  const json = localStorage.getItem(DRAFTS + project)
  if (json === null) return
  for (const [path, { disk, text }] of Object.entries(JSON.parse(json) as Drafts)) {
    if (docs.has(path)) continue
    edit(add(path, disk).model, text)
    await reread(path)
    if (workspace.project !== project) return
    await show(path)
  }
}

window.addEventListener('pagehide', saveDrafts)

registerProviders(
  () => server,
  async (uri) => {
    const path = toPath(uri)
    if (path === undefined) return false
    return load(path).then(
      () => true,
      () => false,
    )
  },
)

monaco.editor.registerEditorOpener({
  async openCodeEditor(_source, uri, place) {
    const path = toPath(uri)
    if (path === undefined) return false
    const range =
      place && 'lineNumber' in place
        ? monaco.Range.fromPositions(monaco.Position.lift(place))
        : place
    await show(path, range)
    return true
  },
})
