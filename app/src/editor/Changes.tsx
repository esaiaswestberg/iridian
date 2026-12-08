import { useEffect, useRef, useState } from 'react'
import { type FileChange, pendingChanges } from '../core'
import { monaco } from './monaco'

/** What has changed in each file, compared with the code that is running. */
export default function Changes({ pending }: { pending: string[] }) {
  const [changes, setChanges] = useState<FileChange[]>([])
  const [wanted, setWanted] = useState<string>()

  // Again whenever there is news, as this is a new list then.
  useEffect(() => {
    let cancelled = false
    const set = (changes: FileChange[]) => {
      if (!cancelled) setChanges(changes)
    }
    pendingChanges().then(set, () => {})
    return () => {
      cancelled = true
    }
  }, [pending])

  const shown = changes.find((change) => change.file === wanted) ?? changes[0]
  return (
    <div className="lock-changes">
      <nav aria-label="Changed files">
        {changes.map((change) => (
          <button
            key={change.file}
            type="button"
            className={change === shown ? 'active' : undefined}
            onClick={() => setWanted(change.file)}
          >
            {change.file}
            {change.before === null && ' (new)'}
            {change.after === null && ' (deleted)'}
          </button>
        ))}
      </nav>
      {shown && <Diff file={shown.file} before={shown.before ?? ''} after={shown.after ?? ''} />}
    </div>
  )
}

export function Diff({ file, before, after }: { file: string; before: string; after: string }) {
  const element = useRef<HTMLDivElement>(null)
  const editor = useRef<monaco.editor.IStandaloneDiffEditor>(null)

  useEffect(() => {
    if (!element.current) return
    const created = monaco.editor.createDiffEditor(element.current, {
      theme: 'iridian',
      automaticLayout: true,
      readOnly: true,
      renderSideBySide: false,
      hideUnchangedRegions: { enabled: true },
      minimap: { enabled: false },
      scrollBeyondLastLine: false,
      fontSize: 13,
    })
    editor.current = created
    return () => {
      editor.current = null
      created.dispose()
    }
  }, [])

  useEffect(() => {
    const language = monaco.languages
      .getLanguages()
      .find(({ extensions }) => extensions?.some((extension) => file.endsWith(extension)))?.id
    const original = monaco.editor.createModel(before, language)
    const modified = monaco.editor.createModel(after, language)
    editor.current?.setModel({ original, modified })
    return () => {
      editor.current?.setModel(null)
      original.dispose()
      modified.dispose()
    }
  }, [file, before, after])

  return <div ref={element} className="lock-diff" />
}
