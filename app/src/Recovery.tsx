import { dismissRecovery, reportCrash, restoreShow, showCrashReport, useCore } from './core'

/** Says that Iridian has ended unexpectedly, and what became of the show. */
export function RecoveryBanner() {
  const recovery = useCore((core) => core.recovery)
  if (!recovery) return null
  const { time, project, restored, paused, report } = recovery
  const name = project?.split('/').at(-1)
  const at = time === null ? '' : ` at ${new Date(time).toLocaleTimeString()}`
  return (
    <section className="recovery" role="alert" aria-label="Recovery">
      <span>
        <strong>Iridian quit unexpectedly{at}.</strong> {restored && 'The show is as it was then.'}
        {restored && paused && ' The transport is paused, so that no sound starts by itself.'}
        {!restored && name && `${name} was not restored.`}
        {!restored && !name && 'What was open then is not known.'}
      </span>
      {!restored && name && (
        <>
          <button type="button" className="primary" onClick={() => restoreShow(true)}>
            Restore {name}
          </button>
          <button type="button" onClick={() => restoreShow(false)}>
            Only open it
          </button>
        </>
      )}
      {report && (
        <>
          <button type="button" title={report} onClick={showCrashReport}>
            Show report
          </button>
          <button
            type="button"
            title="Opens GitHub in your browser. Nothing is sent unless you send it there."
            onClick={reportCrash}
          >
            Report on GitHub…
          </button>
        </>
      )}
      <button type="button" onClick={dismissRecovery}>
        Dismiss
      </button>
    </section>
  )
}
