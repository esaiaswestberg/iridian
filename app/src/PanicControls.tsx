import { releaseAll, setBlackout, setOutputsEnabled, useCore } from './core'

/** For when something goes wrong on stage. */
export function PanicControls() {
  const blackout = useCore((core) => core.blackout)
  const enabled = useCore((core) => core.outputsEnabled)
  return (
    <div className="panic">
      <button
        type="button"
        className={enabled ? '' : 'alert'}
        aria-label="Output"
        aria-pressed={enabled}
        title="Send DMX (⇧⌘E)"
        onClick={() => setOutputsEnabled(!enabled)}
      >
        {enabled ? 'Output on' : 'Output off'}
      </button>
      <button
        type="button"
        className={blackout ? 'alert' : ''}
        aria-pressed={blackout}
        title="Send zeros (⌘B)"
        onClick={() => setBlackout(!blackout)}
      >
        Blackout
      </button>
      <button
        type="button"
        title="Stop effects, release cue stacks, and clear the programmer (⇧⌘R)"
        onClick={releaseAll}
      >
        Release all
      </button>
    </div>
  )
}
