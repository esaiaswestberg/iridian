import type { IDockviewPanelProps } from 'dockview-react'
import { type MouseEvent, useEffect, useRef, useState } from 'react'
import { ColorArea } from './controls'
import {
  type Attribute,
  type AttributeValue,
  clearProgrammer,
  type Part,
  partValues,
  program,
  type Programmed,
  programmerCode,
  useCore,
  usePlayback,
  useRig,
} from './core'

/** How often values are updated, in milliseconds. */
const INTERVAL = 200

/** Sets fixtures by hand. */
export function ProgrammerPanel({ api }: IDockviewPanelProps) {
  const { fixtures } = useRig()
  const programmed = usePlayback((playback) => playback.programmer)
  const locked = useCore((core) => core.lock.locked)
  const [wanted, setSelected] = useState<string[]>([])
  const [code, setCode] = useState<string>()

  if (fixtures.length === 0) return <div className="placeholder">The show has no fixtures</div>

  const parts = fixtures.flatMap((fixture) => fixture.parts)
  // In the order of the code. Some may be gone.
  const selected = parts.filter((part) => wanted.includes(part.name))
  const names = selected.map((part) => part.name)
  return (
    <div className="programmer">
      <SelectionList
        selected={names}
        programmed={programmed}
        onSelect={(names) => setSelected(names)}
      />
      <div className="programmer-main">
        <header>
          {locked && <strong className="live">Live</strong>}
          <span className="programmer-count">
            {names.length === 0 ? 'Nothing selected' : `${names.length} selected`}
          </span>
          <button
            type="button"
            disabled={programmed.length === 0}
            onClick={() => void programmerCode(names).then(setCode)}
          >
            Export as code
          </button>
          <button type="button" disabled={programmed.length === 0} onClick={clearProgrammer}>
            Clear programmer
          </button>
        </header>
        {code !== undefined && <Export code={code} onClose={() => setCode(undefined)} />}
        {selected[0] && (
          <Attributes
            key={names.join('\n')}
            api={api}
            first={selected[0]}
            selected={selected}
            programmed={programmed}
          />
        )}
        {names.length === 0 && (
          <p className="hint">
            Select fixtures or groups to set them by hand. That is on top of everything else, until
            you clear it. ⌘-click selects more, and ⇧-click selects all in between.
          </p>
        )}
      </div>
    </div>
  )
}

function SelectionList(props: {
  selected: string[]
  programmed: Programmed[]
  onSelect: (names: string[]) => void
}) {
  const { selected, programmed, onSelect } = props
  const { fixtures, groups } = useRig()
  // Where ⇧-click starts from.
  const [from, setFrom] = useState<string>()
  const all = fixtures.flatMap((fixture) => fixture.parts.map((part) => part.name))
  const set = new Set(programmed.map(({ part }) => part))

  const toggle = (names: string[]) => {
    const has = names.every((name) => selected.includes(name))
    const others = selected.filter((name) => !names.includes(name))
    onSelect(has ? others : [...others, ...names])
  }
  const click = (e: MouseEvent, name: string) => {
    const [start, end] = [all.indexOf(from ?? ''), all.indexOf(name)]
    if (e.shiftKey && start >= 0) {
      const between = all.slice(Math.min(start, end), Math.max(start, end) + 1)
      const isCell = (name: string) => !fixtures.some(({ parts }) => parts[0]?.name === name)
      const range = isCell(name) ? between : between.filter((name) => !isCell(name))
      onSelect([...new Set([...selected, ...range])])
      return
    }
    setFrom(name)
    if (e.metaKey || e.ctrlKey) toggle([name])
    else onSelect([name])
  }
  const row = (name: string) => (
    <button type="button" aria-pressed={selected.includes(name)} onClick={(e) => click(e, name)}>
      <span>{name}</span>
      {set.has(name) && <span className="programmed" title="Set by hand" />}
    </button>
  )
  return (
    <nav className="groups programmer-list" aria-label="Selection">
      <div className="buttons">
        <button
          type="button"
          onClick={() => onSelect(fixtures.flatMap(({ parts }) => parts[0]?.name ?? []))}
        >
          All
        </button>
        <button type="button" disabled={selected.length === 0} onClick={() => onSelect([])}>
          None
        </button>
      </div>
      {groups.length > 0 && <h3>Groups</h3>}
      {groups.map(({ name, members }) => {
        const names = members.map((member) => member.name)
        return (
          <button
            key={name}
            type="button"
            aria-pressed={names.length > 0 && names.every((name) => selected.includes(name))}
            onClick={(e) => {
              if (e.metaKey || e.ctrlKey || e.shiftKey) toggle(names)
              else onSelect(names)
            }}
          >
            <span>{name}</span>
          </button>
        )
      })}
      <h3>Fixtures</h3>
      {fixtures.map(({ id, parts }) =>
        parts.length === 1 ? (
          <div key={id}>{row(id)}</div>
        ) : (
          <details key={id}>
            <summary>{row(id)}</summary>
            {parts.slice(1).map((part) => (
              <div key={part.name} className="cell">
                {row(part.name)}
              </div>
            ))}
          </details>
        ),
      )}
    </nav>
  )
}

function Attributes(props: {
  api: IDockviewPanelProps['api']
  first: Part
  selected: Part[]
  programmed: Programmed[]
}) {
  const { api, first, selected, programmed } = props
  const [values, setValues] = useState<Record<string, AttributeValue>>({})
  useEffect(() => {
    let stopped = false
    const update = () => {
      if (!api.isVisible) return
      void partValues(first.name).then((values) => {
        if (!stopped) setValues(values)
      })
    }
    update()
    const timer = setInterval(update, INTERVAL)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  }, [api, first.name])

  // All that any of them has.
  const attributes = new Map<string, Attribute>()
  for (const attribute of selected.flatMap((part) => part.attributes)) {
    if (!attributes.has(attribute.name)) attributes.set(attribute.name, attribute)
  }
  const { fixtures } = useRig()
  // What is set for a fixture may be set for its cells.
  const covered = new Set(
    selected.flatMap(({ name }) => {
      const fixture = fixtures.find(({ parts }) => parts[0]?.name === name)
      return fixture ? fixture.parts.map((part) => part.name) : [name]
    }),
  )
  const names = selected.map((part) => part.name)
  return (
    <div className="attributes">
      {[...attributes.values()].map((attribute) => {
        const { name } = attribute
        const set = programmed.find((p) => p.attribute === name && covered.has(p.part))
        return (
          <div key={name} className={set ? 'attribute set' : 'attribute'}>
            <span className="attribute-name">{titleOf(name)}</span>
            <AttributeInput
              attribute={attribute}
              value={set?.value ?? values[name]}
              onChange={(value) => program(names, name, value)}
            />
            <button
              type="button"
              aria-label={`Release ${titleOf(name)}`}
              title="Take it back"
              disabled={!set}
              onClick={() => program(names, name, null)}
            >
              ×
            </button>
          </div>
        )
      })}
    </div>
  )
}

/** `prismRotation` as `Prism rotation`. */
function titleOf(name: string) {
  const words = name === 'color' ? 'colour' : name.replace(/[A-Z]/g, (c) => ` ${c.toLowerCase()}`)
  return words.slice(0, 1).toUpperCase() + words.slice(1)
}

interface InputProps {
  attribute: Attribute
  value: AttributeValue | undefined
  onChange: (value: AttributeValue) => void
}

const WHITE = { red: 1, green: 1, blue: 1 }

function AttributeInput({ attribute, value, onChange }: InputProps) {
  const { name, kind, options } = attribute
  const title = titleOf(name)
  switch (kind) {
    case 'color':
      return (
        <div className="control color-area">
          <ColorArea
            label={title}
            value={typeof value === 'object' ? value : WHITE}
            onChange={onChange}
          />
        </div>
      )
    case 'strobe':
      return (
        <div className="attribute-input">
          {['open', 'closed'].map((state) => (
            <button
              key={state}
              type="button"
              aria-pressed={value === state}
              onClick={() => onChange(state)}
            >
              {state === 'open' ? 'Open' : 'Closed'}
            </button>
          ))}
          <NumberInput attribute={attribute} value={value} onChange={onChange} />
        </div>
      )
    case 'options':
      return (
        <select
          aria-label={title}
          value={typeof value === 'string' ? value : ''}
          onChange={(e) => onChange(e.currentTarget.value)}
        >
          {typeof value !== 'string' && <option value="" />}
          {options.map((option) => (
            <option key={option}>{option}</option>
          ))}
        </select>
      )
    case 'number':
      return <NumberInput attribute={attribute} value={value} onChange={onChange} />
  }
}

/** Those that are in degrees. */
const ANGLES = ['pan', 'tilt', 'zoom']

function NumberInput({ attribute, value, onChange }: InputProps) {
  const { name, kind, range } = attribute
  const [min, max] = range
  const [unit, scale] = ANGLES.includes(name)
    ? ['°', 1]
    : kind === 'strobe'
      ? ['Hz', 1]
      : ['%', 100]
  // While it is being moved, what it is now may be old.
  const [moving, setMoving] = useState<number>()
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const actual = typeof value === 'number' ? value : Math.max(min, 0)
  const set = (value: number) => {
    setMoving(value)
    clearTimeout(timer.current)
    timer.current = setTimeout(() => setMoving(undefined), 500)
    onChange(value)
  }
  useEffect(() => () => clearTimeout(timer.current), [])
  const shown = moving ?? actual
  const title = titleOf(name)
  return (
    <div className="attribute-input">
      <input
        type="range"
        aria-label={title}
        min={min}
        max={max}
        step={(max - min) / 1000}
        value={shown}
        onChange={(e) => set(Number(e.currentTarget.value))}
      />
      <NumberField
        label={`${title} in ${unit}`}
        value={Math.round(shown * scale * 10) / 10}
        onChange={(value) => set(Math.min(Math.max(value / scale, min), max))}
      />
      <span className="hint">{unit}</span>
    </div>
  )
}

/** A number that can be typed. */
function NumberField(props: { label: string; value: number; onChange: (value: number) => void }) {
  const { label, value, onChange } = props
  // While it is being typed.
  const [text, setText] = useState<string>()
  const done = () => {
    const number = text === undefined || text.trim() === '' ? NaN : Number(text.replace(',', '.'))
    if (Number.isFinite(number)) onChange(number)
    setText(undefined)
  }
  return (
    <input
      type="text"
      inputMode="decimal"
      aria-label={label}
      value={text ?? value}
      onChange={(e) => setText(e.currentTarget.value)}
      onBlur={done}
      onKeyDown={(e) => {
        if (e.key === 'Enter') done()
        if (e.key === 'Escape') setText(undefined)
      }}
    />
  )
}

function Export({ code, onClose }: { code: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="programmer-code">
      <pre>{code === '' ? 'Nothing of the selection is set by hand.' : code}</pre>
      <div className="buttons">
        <button
          type="button"
          disabled={code === ''}
          onClick={() => void navigator.clipboard.writeText(code).then(() => setCopied(true))}
        >
          {copied ? 'Copied' : 'Copy'}
        </button>
        <button type="button" onClick={onClose}>
          Close
        </button>
      </div>
    </div>
  )
}
