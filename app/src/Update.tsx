import { useState } from 'react'
import { dismissUpdate, installUpdate, useCore } from './core'

/** Says that there is a new version, and installs it when the user says so. */
export function UpdateBanner() {
  const update = useCore((core) => core.update)
  const locked = useCore((core) => core.lock.locked)
  const [error, setError] = useState<string>()
  if (update.state === 'none') return null
  const install = () => {
    setError(undefined)
    installUpdate().catch((error: unknown) => setError(String(error)))
  }
  return (
    <section className="update" role="status" aria-label="Update">
      {update.state === 'available' && (
        <>
          <span>
            <strong>Iridian {update.version} is available.</strong>{' '}
            {locked
              ? 'It can be installed once Show Lock is off.'
              : 'Installing it restarts Iridian, which stops the output for a few seconds.'}
          </span>
          {update.notes && (
            <details>
              <summary>What is new</summary>
              <p className="update-notes">{update.notes}</p>
            </details>
          )}
          <button type="button" className="primary" disabled={locked} onClick={install}>
            Install and restart
          </button>
          <button type="button" onClick={dismissUpdate}>
            Not now
          </button>
        </>
      )}
      {update.state === 'downloading' && (
        <span>
          Downloading the update
          {update.progress !== null && ` (${Math.round(update.progress * 100)} %)`}…
        </span>
      )}
      {update.state === 'failed' && (
        <>
          <span>
            <strong>Iridian {update.version} was not installed.</strong> {update.message}
          </span>
          <button type="button" onClick={dismissUpdate}>
            Dismiss
          </button>
        </>
      )}
      {/* A failed update says why itself. */}
      {error && update.state !== 'failed' && <span className="error">{error}</span>}
    </section>
  )
}
