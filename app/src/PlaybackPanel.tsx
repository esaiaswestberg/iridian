import { useEffect, useRef } from 'react'
import { type CueStack, type Effect, play, selectStack, usePlayback } from './core'

/** The effects and cue stacks of the show. */
export function PlaybackPanel() {
  const effects = usePlayback((playback) => playback.effects)
  const stacks = usePlayback((playback) => playback.stacks)
  if (effects.length === 0 && stacks.length === 0) {
    return (
      <div className="placeholder">
        The show has no effects or cue stacks. Add some with effect() and cueStack()
      </div>
    )
  }
  return (
    <div className="panel playback">
      {stacks.map((stack) => (
        <section key={stack.name} className="cue-stack" aria-label={stack.name}>
          <header>
            <h3>{stack.name}</h3>
            <button
              type="button"
              disabled={stack.current === null}
              onClick={() => play({ type: 'releaseStack', stack: stack.name, fade: 0 })}
            >
              Release
            </button>
          </header>
          <Cues stack={stack} />
          <Transport stack={stack} />
        </section>
      ))}
      {effects.length > 0 && (
        <section className="effects" aria-label="Effects">
          <h3>Effects</h3>
          <ul>
            {effects.map((effect) => (
              <EffectRow key={effect.name} effect={effect} />
            ))}
          </ul>
        </section>
      )}
    </div>
  )
}

function EffectRow({ effect: { name, running, level } }: { effect: Effect }) {
  return (
    <li>
      <button
        type="button"
        className={running ? 'running' : ''}
        aria-pressed={running}
        onClick={() => play({ type: running ? 'stopEffect' : 'startEffect', name })}
      >
        <span>{name}</span>
        <span className="hint">{running ? 'Stop' : 'Start'}</span>
        <Progress value={level} />
      </button>
    </li>
  )
}

/** A cue stack on a surface. */
export function CueStackControl({ stack: name }: { stack: string }) {
  const stack = usePlayback((playback) => playback.stacks.find((stack) => stack.name === name))
  if (!stack) return null
  return (
    <section className="cue-stack" aria-label={name}>
      <span className="cue-stack-name">{name}</span>
      <Cues stack={stack} />
      <Transport stack={stack} />
    </section>
  )
}

function Cues({ stack: { name, cues, current, next, progress } }: { stack: CueStack }) {
  const list = useRef<HTMLOListElement>(null)
  useEffect(() => {
    const cue = list.current?.querySelector<HTMLElement>('[aria-current]')
    if (!list.current || !cue) return
    // So that the one before and the one after it can be seen as well. Nothing else is scrolled.
    const { offsetTop, offsetHeight } = cue
    list.current.scrollTop =
      offsetTop - list.current.offsetTop - (list.current.clientHeight - offsetHeight) / 2
  }, [current])
  return (
    <ol ref={list} className="cues">
      {cues.map((cue) => (
        <li key={cue}>
          <button
            type="button"
            aria-current={cue === current || undefined}
            title={`Go to ${cue}`}
            onClick={() => play({ type: 'goTo', stack: name, cue })}
          >
            <span>{cue}</span>
            {cue === next && <span className="hint">Next</span>}
            {cue === current && <Progress value={progress} />}
          </button>
        </li>
      ))}
    </ol>
  )
}

function Transport({ stack: { name, cues, current, next } }: { stack: CueStack }) {
  const hasKeys = usePlayback((playback) => selectStack(playback)?.name === name)
  return (
    <div className="transport">
      <button
        type="button"
        disabled={current === null || cues[0] === current}
        title={hasKeys ? 'Back (⇧⌘↩)' : undefined}
        onClick={() => play({ type: 'back', stack: name })}
      >
        Back
      </button>
      <button
        type="button"
        className="go"
        disabled={next === null}
        title={hasKeys ? 'Go (⌘↩)' : undefined}
        onClick={() => play({ type: 'go', stack: name })}
      >
        Go{hasKeys && <kbd>⌘↩</kbd>}
      </button>
    </div>
  )
}

function Progress({ value }: { value: number }) {
  return <span className="progress" style={{ transform: `scaleX(${value})` }} />
}
