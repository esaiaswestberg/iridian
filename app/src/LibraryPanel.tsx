import { type DragEvent, lazy, Suspense, useEffect, useMemo, useState } from 'react'
import {
  addFixture,
  chooseFixtureFile,
  type FixtureChannel,
  type FixturePreview,
  type Library,
  library as loadLibrary,
  previewFixtureFile,
  previewLibraryFixture,
  syncLibrary,
  useCore,
} from './core'
import { openLocation } from './editor/location'

// It uses the editor, which is large.
const Diff = lazy(() => import('./editor/Changes').then(({ Diff }) => ({ default: Diff })))

/** The largest file that can be imported, in bytes. */
const MAX_SIZE = 100_000_000

/** How many are listed at once. Whoever looks for something types more. */
const MOST = 200

/** Text to search in, or for: without accents, and without what people write differently. */
function plain(text: string) {
  return text
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim()
}

export function LibraryPanel() {
  const project = useCore((core) => core.project?.path)
  // What is being looked at is for this project.
  return <Browser key={project} />
}

function Browser() {
  const [library, setLibrary] = useState<Library>()
  const [search, setSearch] = useState('')
  const [syncing, setSyncing] = useState(false)
  const [chosen, setChosen] = useState<string>()
  const [preview, setPreview] = useState<FixturePreview>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const [dropping, setDropping] = useState(false)

  useEffect(() => {
    let cancelled = false
    loadLibrary().then(
      (library) => !cancelled && setLibrary(library),
      (e: unknown) => !cancelled && setError(String(e)),
    )
    return () => {
      cancelled = true
    }
  }, [])

  const searchable = useMemo(
    () =>
      (library?.fixtures ?? []).map((fixture) => {
        const text = plain(`${fixture.manufacturer} ${fixture.name}`)
        return { fixture, text: `${text} ${text.replaceAll(' ', '')}` }
      }),
    [library],
  )
  const found = useMemo(() => {
    const words = plain(search).split(' ')
    const fits = ({ text }: { text: string }) => words.every((word) => text.includes(word))
    return searchable.filter(fits).map(({ fixture }) => fixture)
  }, [searchable, search])

  const sync = () => {
    setSyncing(true)
    setError(undefined)
    syncLibrary()
      .then(setLibrary, (e: unknown) => setError(String(e)))
      .finally(() => setSyncing(false))
  }

  /** Shows something once it has been read. */
  const look = (wanted: Promise<FixturePreview | null>, key?: string) => {
    setChosen(key)
    setBusy(true)
    setError(undefined)
    wanted
      .then(
        (preview) => preview && setPreview(preview),
        (e: unknown) => {
          setPreview(undefined)
          setError(String(e))
        },
      )
      .finally(() => setBusy(false))
  }

  const drag = (event: DragEvent) => {
    if (!event.dataTransfer.types.includes('Files')) return
    event.preventDefault()
    event.stopPropagation()
    event.dataTransfer.dropEffect = 'copy'
    setDropping(true)
  }
  const drop = (event: DragEvent) => {
    setDropping(false)
    const file = event.dataTransfer.files[0]
    if (!file) return
    event.preventDefault()
    event.stopPropagation()
    if (busy) return
    if (file.size > MAX_SIZE) setError('The file is too large')
    else look(previewFixtureFile(file))
  }

  const count = library?.fixtures.length ?? 0
  return (
    <div
      className={dropping ? 'library dropping' : 'library'}
      onDragEnter={drag}
      onDragOver={drag}
      onDragLeave={() => setDropping(false)}
      onDrop={drop}
    >
      <div className="library-bar">
        <input
          type="search"
          aria-label="Search"
          placeholder="Search by manufacturer or model"
          value={search}
          autoCorrect="off"
          spellCheck={false}
          disabled={count === 0}
          onChange={(e) => setSearch(e.target.value)}
        />
        <button type="button" disabled={busy} onClick={() => look(chooseFixtureFile())}>
          Import file…
        </button>
        {library?.synced != null && (
          <button
            type="button"
            disabled={syncing}
            title={`Downloaded on ${new Date(library.synced).toLocaleDateString()}`}
            onClick={sync}
          >
            {syncing ? 'Updating…' : 'Update'}
          </button>
        )}
      </div>
      {error && (
        <p className="library-error error" role="alert">
          {error}
        </p>
      )}
      <div className={preview ? 'library-content detail' : 'library-content'}>
        <div className="library-list">
          {library?.synced === null && (
            <div className="library-empty">
              <p>
                The Open Fixture Library has hundreds of fixtures. Once downloaded, it works
                offline.
              </p>
              <button type="button" className="primary" disabled={syncing} onClick={sync}>
                {syncing ? 'Downloading…' : 'Download it'}
              </button>
            </div>
          )}
          {found.slice(0, MOST).map(({ key, manufacturer, name, categories }) => (
            <button
              key={key}
              type="button"
              className={key === chosen ? 'active' : undefined}
              title={categories.join(', ')}
              disabled={busy}
              onClick={() => look(previewLibraryFixture(key), key)}
            >
              <span className="hint">{manufacturer}</span> {name}
            </button>
          ))}
          {found.length > MOST && (
            <p className="hint">And {found.length - MOST} more. Search for them.</p>
          )}
          {count > 0 && found.length === 0 && (
            <p className="hint">
              Nothing found. GDTF and QLC+ files can be imported, or dropped here.
            </p>
          )}
        </div>
        {preview && (
          <Details
            // Not the same for those that are added.
            key={preview.path}
            preview={preview}
            onChange={setPreview}
            onClose={() => {
              setPreview(undefined)
              setChosen(undefined)
            }}
          />
        )}
      </div>
    </div>
  )
}

function Details(props: {
  preview: FixturePreview
  onChange: (preview: FixturePreview) => void
  onClose: () => void
}) {
  const { preview, onChange, onClose } = props
  const [adding, setAdding] = useState(false)
  const [message, setMessage] = useState<string>()
  const locked = useCore((core) => core.lock.locked)
  const modes = useMemo(() => {
    const { compare } = new Intl.Collator(undefined, { numeric: true })
    return [...preview.modes].sort((a, b) => compare(a.name, b.name))
  }, [preview])
  const [wanted, setWanted] = useState<string>()
  const mode = modes.find(({ name }) => name === wanted) ?? modes[0]

  const add = () => {
    setAdding(true)
    setMessage(undefined)
    addFixture(preview.id)
      .then(
        ({ conflict, preview }) => {
          onChange(preview)
          if (conflict) setMessage('The file has changed in the meantime. Look at it again.')
        },
        (e: unknown) => setMessage(String(e)),
      )
      .finally(() => setAdding(false))
  }

  return (
    <section className="library-details" aria-label={preview.name}>
      <header>
        <button type="button" aria-label="Back to the list" onClick={onClose}>
          ‹
        </button>
        <h2>
          <span className="hint">{preview.manufacturer}</span> {preview.name}
        </h2>
        {preview.file === 'new' && (
          <button type="button" className="primary" disabled={adding} onClick={add}>
            Add to project
          </button>
        )}
        {preview.file === 'different' && (
          <button type="button" className="primary" disabled={adding} onClick={add}>
            Replace
          </button>
        )}
      </header>
      {message && (
        <p className="error" role="alert">
          {message}
        </p>
      )}
      {preview.file === 'different' && (
        <>
          <p className="warning">
            {preview.change
              ? `${preview.path} is different. This is what replacing it would change:`
              : `${preview.model} is different, and would be replaced.`}
            {preview.change && preview.replacesModel && ' Its 3D model would be replaced, too.'}
          </p>
          {preview.change && (
            <div className="library-diff">
              <Suspense>
                <Diff file={preview.path} {...preview.change} />
              </Suspense>
            </div>
          )}
        </>
      )}
      {preview.file === 'same' && <Usage preview={preview} mode={mode?.name} locked={locked} />}
      {preview.file === 'new' && (
        <p className="hint">
          It will be in {preview.path}
          {preview.model && ', with its 3D model next to it'}.
        </p>
      )}
      <label>
        Mode{' '}
        <select value={mode?.name} onChange={(e) => setWanted(e.target.value)}>
          {modes.map(({ name, channels }) => (
            <option key={name} value={name}>
              {name} ({channels.length === 1 ? '1 channel' : `${channels.length} channels`})
            </option>
          ))}
        </select>
      </label>
      {mode && <Channels channels={mode.channels} />}
      {preview.notes.length > 0 && (
        <details>
          <summary>Not converted ({preview.notes.length})</summary>
          <ul>
            {preview.notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        </details>
      )}
      {preview.origin.map((line) => (
        <p key={line} className="hint">
          {line}
        </p>
      ))}
    </section>
  )
}

/** How to use a fixture that is in the project. */
function Usage(props: { preview: FixturePreview; mode: string | undefined; locked: boolean }) {
  const { preview, mode = '', locked } = props
  const [copied, setCopied] = useState(false)
  const quote = (text: string) => `'${text.replace(/[\\']/g, '\\$&')}'`
  const module = preview.path.replace(/^fixtures\//, '@fixtures/').replace(/\.ts$/, '')
  const id = preview.export.charAt(0).toLowerCase() + preview.export.slice(1)
  const code = [
    `import { ${preview.export} } from ${quote(module)}`,
    '',
    `fixture(${preview.export}, { id: ${quote(id)}, patch: '1.1', mode: ${quote(mode)} })`,
  ].join('\n')

  // For a while.
  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 1500)
    return () => clearTimeout(timer)
  }, [copied])

  return (
    <div className="library-usage">
      <p>
        It is in the project{locked && '. With Show Lock, the show uses it once you apply changes'}.
      </p>
      <pre>{code}</pre>
      <div className="buttons">
        <button
          type="button"
          onClick={() => void navigator.clipboard.writeText(code).then(() => setCopied(true))}
        >
          {copied ? 'Copied' : 'Copy'}
        </button>
        <button
          type="button"
          onClick={() => openLocation({ file: preview.path, line: 1, column: 1 })}
        >
          Open
        </button>
      </div>
    </div>
  )
}

function Channels({ channels }: { channels: FixtureChannel[] }) {
  return (
    <table className="library-channels">
      <thead>
        <tr>
          <th scope="col">Channel</th>
          <th scope="col">Name</th>
          <th scope="col">Attribute</th>
        </tr>
      </thead>
      <tbody>
        {channels.map(({ name, attribute, fine, cell }, i) => (
          <tr key={name}>
            <td>{i + 1}</td>
            <td>{name}</td>
            <td>
              {attribute}
              {fine && ' (fine)'}
              {cell !== null && <span className="hint"> cell {cell}</span>}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}
