import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState } from 'react'
import {
  aiConfig,
  chooseShortcut,
  newAiToken,
  setAiIntegration,
  setAiPort,
  setCheckUpdates,
  setScale,
  setShortcut,
  setTheme,
  type ShortcutAction,
  type Theme,
  useCore,
} from './core'

const ACTIONS: [ShortcutAction, string][] = [
  ['blackout', 'Blackout'],
  ['releaseAll', 'Release all'],
  ['outputEnabled', 'Output on or off'],
]

const MODIFIERS: [string, string, (e: React.KeyboardEvent) => boolean][] = [
  ['Control', '⌃', (e) => e.ctrlKey],
  ['Alt', '⌥', (e) => e.altKey],
  ['Shift', '⇧', (e) => e.shiftKey],
  ['Super', '⌘', (e) => e.metaKey],
]

/** Such as ⌃⌥⌘B for `Control+Alt+Super+KeyB`. */
function readable(keys: string) {
  const parts = keys.split('+').map((part) => {
    const modifier = MODIFIERS.find(([name]) => name === part)
    return modifier ? modifier[1] : part.replace(/^(Key|Digit)/, '')
  })
  return parts.join('')
}

function ShortcutSetting({ action, name }: { action: ShortcutAction; name: string }) {
  const keys = useCore((core) => core.settings.shortcuts[action])
  const problem = useCore((core) => core.shortcutProblems.find(([a]) => a === action)?.[1])
  const [choosing, setChoosing] = useState(false)
  const [error, setError] = useState<string>()

  const choose = (choosing: boolean) => {
    setChoosing(choosing)
    chooseShortcut(choosing)
  }
  const set = async (keys: string | null) => {
    try {
      await setShortcut(action, keys)
      setError(undefined)
    } catch (error) {
      setError(String(error))
    }
  }
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!choosing || e.key === 'Tab') return
    e.preventDefault()
    e.stopPropagation()
    if (e.key === 'Escape') {
      choose(false)
    } else if (!['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) {
      setChoosing(false)
      const modifiers = MODIFIERS.filter(([, , held]) => held(e)).map(([name]) => name)
      // Which listens again, with whatever the keys are now.
      void set([...modifiers, e.code].join('+')).then(() => chooseShortcut(false))
    }
  }

  return (
    <>
      <span id={`shortcut-${action}`}>{name}</span>
      <button
        type="button"
        className="keys"
        aria-labelledby={`shortcut-${action} keys-${action}`}
        onClick={() => choose(!choosing)}
        onBlur={() => choosing && choose(false)}
        onKeyDown={onKeyDown}
      >
        <span id={`keys-${action}`}>
          {choosing ? 'Press keys…' : keys === null ? 'Off' : readable(keys)}
        </span>
      </button>
      <button
        type="button"
        disabled={keys === null}
        aria-label={`Turn off the shortcut for ${name}`}
        onClick={() => void set(null)}
      >
        Turn off
      </button>
      {(error ?? problem) && (
        <span className="settings-problem error" role="alert">
          {error ?? problem}
        </span>
      )}
    </>
  )
}

/** In percent. The same as in src-tauri/src/appearance.rs. */
const SCALES = [75, 80, 90, 100, 110, 125, 150, 175, 200]

function Appearance() {
  const { theme, scale } = useCore((core) => core.settings)
  const [error, setError] = useState<string>()
  const set = (change: Promise<void>) => {
    change.then(
      () => setError(undefined),
      (error: unknown) => setError(String(error)),
    )
  }
  return (
    <section>
      <h3>Appearance</h3>
      <div className="settings-appearance">
        <label htmlFor="theme">Theme</label>
        <select
          id="theme"
          value={theme}
          onChange={(e) => set(setTheme(e.currentTarget.value as Theme))}
        >
          <option value="dark">Dark</option>
          <option value="lowLight">Low light</option>
        </select>
        <label htmlFor="scale">Size</label>
        <select
          id="scale"
          value={scale}
          onChange={(e) => set(setScale(Number(e.currentTarget.value)))}
        >
          {/* One that was set by hand as well. */}
          {[...new Set([...SCALES, scale])]
            .sort((a, b) => a - b)
            .map((scale) => (
              <option key={scale} value={scale}>
                {scale}%
              </option>
            ))}
        </select>
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  )
}

function Updates() {
  const check = useCore((core) => core.settings.checkUpdates)
  const can = useCore((core) => core.canUpdate)
  return (
    <section>
      <h3>Updates</h3>
      <label className="switch">
        <input
          type="checkbox"
          checked={check && can}
          disabled={!can}
          onChange={(e) => void setCheckUpdates(e.currentTarget.checked)}
        />
        Look for updates
      </label>
      <p className="hint">
        {can
          ? 'Iridian asks before it installs one, and never while Show Lock is on. Without a network, there are no updates, and nothing else changes.'
          : 'This build of Iridian cannot be updated.'}
      </p>
    </section>
  )
}

/** A text to paste somewhere, with a button that copies it. */
function Snippet({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false)
  const copy = () => {
    void navigator.clipboard.writeText(text).then(() => {
      setCopied(true)
      setTimeout(() => setCopied(false), 1500)
    })
  }
  return (
    <div className="settings-snippet">
      <div className="settings-snippet-title">
        <span>{label}</span>
        <button type="button" onClick={copy}>
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
      <pre>{text}</pre>
    </div>
  )
}

function AiIntegration() {
  const on = useCore((core) => core.settings.aiIntegration)
  const port = useCore((core) => core.settings.aiPort)
  const { running, error: problem } = useCore((core) => core.ai)
  const [config, setConfig] = useState<{ claudeCode: string; claudeDesktop: string }>()
  const [error, setError] = useState<string>()
  const run = (change: Promise<unknown>) => {
    change.then(
      () => setError(undefined),
      (error: unknown) => setError(String(error)),
    )
  }
  const showConfig = () =>
    run(
      aiConfig().then((config) => {
        setConfig(config)
      }),
    )
  const changePort = (text: string) => {
    const wanted = Number(text)
    if (wanted !== port) {
      setConfig(undefined)
      run(setAiPort(wanted))
    }
  }
  return (
    <section>
      <h3>AI integration</h3>
      <label className="switch">
        <input
          type="checkbox"
          checked={on}
          onChange={(e) => {
            setConfig(undefined)
            run(setAiIntegration(e.currentTarget.checked))
          }}
        />
        Let AI assistants program the open project
      </label>
      <p className="hint">
        For Claude Code, Claude Desktop and other MCP clients on this Mac. They can read and change
        the project&apos;s files, and deleting one asks you first. Nothing works while Show Lock is
        on.
      </p>
      {on && (
        <div className="settings-appearance">
          <label htmlFor="ai-port">Port</label>
          <input
            id="ai-port"
            key={port}
            type="number"
            min={1024}
            max={65535}
            defaultValue={port}
            onBlur={(e) => changePort(e.currentTarget.value)}
            onKeyDown={(e) => e.key === 'Enter' && changePort(e.currentTarget.value)}
          />
          <span>Token</span>
          <button
            type="button"
            onClick={() => {
              setConfig(undefined)
              run(newAiToken())
            }}
          >
            Make a new one
          </button>
        </div>
      )}
      {on &&
        running &&
        (config ? (
          <>
            <Snippet label="Claude Code: run in a terminal" text={config.claudeCode} />
            <Snippet
              label="Claude Desktop: add to claude_desktop_config.json"
              text={config.claudeDesktop}
            />
            <p className="hint">The token is secret: whoever has it can change your shows.</p>
          </>
        ) : (
          <button type="button" onClick={showConfig}>
            Show the configuration for clients
          </button>
        ))}
      {(error ?? problem) && (
        <p className="error" role="alert">
          {error ?? problem}
        </p>
      )}
    </section>
  )
}

/** Opened from the menu, or with ⌘, */
export function Settings() {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const listening = listen('settings', () => {
      if (!dialog.current?.open) dialog.current?.showModal()
    })
    return () => void listening.then((stop) => stop())
  }, [])
  return (
    <dialog ref={dialog} className="settings" aria-labelledby="settings-title">
      <h2 id="settings-title">Settings</h2>
      <Appearance />
      <Updates />
      <AiIntegration />
      <section>
        <h3>Panic shortcuts</h3>
        <p className="hint">
          They work while a project is open, in other apps as well, and even if this window is
          stuck.
        </p>
        <div className="settings-shortcuts">
          {ACTIONS.map(([action, name]) => (
            <ShortcutSetting key={action} action={action} name={name} />
          ))}
        </div>
      </section>
      <form method="dialog">
        <button type="submit" className="primary">
          Done
        </button>
      </form>
    </dialog>
  )
}
