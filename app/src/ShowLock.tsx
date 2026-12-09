import { lazy, Suspense, useState } from 'react'
import { applyChanges, setLocked, useCore } from './core'
import { openLocation } from './editor/location'

// It uses the editor, which is large.
const Changes = lazy(() => import('./editor/Changes'))

const MOST_PROBLEMS = 3

export function LockButton() {
  const locked = useCore((core) => core.lock.locked)
  const running = useCore((core) => core.script?.loadTime != null)
  return (
    <button
      type="button"
      className={locked ? 'lock-button locked' : 'lock-button'}
      aria-pressed={locked}
      disabled={!locked && !running}
      title="Changes to files wait until you apply them (⌘L)"
      onClick={() => setLocked(!locked)}
    >
      Show Lock
    </button>
  )
}

function count(n: number, what: string) {
  return `${n} ${what}${n === 1 ? '' : 's'}`
}

export function LockBanner() {
  const { locked, pending, applying, problems } = useCore((core) => core.lock)
  const [showing, setShowing] = useState(false)
  if (!locked) return null
  const changed = pending.length > 0
  return (
    <section className="lock" aria-label="Show Lock">
      <div className="lock-banner">
        <strong>Show Lock</strong>
        <span role="status">
          {!changed && 'Changes to files wait until you apply them.'}
          {changed && `Changes pending in ${count(pending.length, 'file')}.`}
          {applying && ' Checking them…'}
        </span>
        {changed && (
          <>
            <button type="button" aria-expanded={showing} onClick={() => setShowing(!showing)}>
              {showing ? 'Hide changes' : 'Show changes'}
            </button>
            <button
              type="button"
              className="primary"
              title="⇧⌘L"
              disabled={applying}
              onClick={applyChanges}
            >
              Apply
            </button>
          </>
        )}
      </div>
      {problems.length > 0 && (
        <ul className="lock-problems" role="alert">
          {problems.slice(0, MOST_PROBLEMS).map(({ message, location }, i) => (
            <li key={i}>
              <span>{i === 0 ? `Not applied. ${message}` : message}</span>
              {location && (
                <button
                  type="button"
                  className="log-location"
                  onClick={() => openLocation(location)}
                >
                  {location.file}:{location.line}
                </button>
              )}
            </li>
          ))}
          {problems.length > MOST_PROBLEMS && (
            <li>And {count(problems.length - MOST_PROBLEMS, 'more problem')}</li>
          )}
        </ul>
      )}
      {changed && showing && (
        <Suspense>
          <Changes pending={pending} />
        </Suspense>
      )}
    </section>
  )
}
