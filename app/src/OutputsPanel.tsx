import { useState } from 'react'
import { editOutput, type Output, type OutputConfig, setOutputEnabled, useCore } from './core'

const stateText = {
  idle: 'Idle: the show does not use its universes',
  connected: 'Sending',
  failing: 'Failing',
  disabled: 'Off',
}

const typeNames: Record<string, string> = {
  artnet: 'Art-Net',
  sacn: 'sACN',
  'enttec-pro': 'Enttec Pro',
  'open-dmx': 'Open DMX',
  dmxking: 'DMXking',
  udmx: 'uDMX',
  eurolite: 'Eurolite',
}

export function OutputsPanel() {
  const { list, overridden } = useCore((core) => core.outputs)
  // Which output is being edited. One that is being added comes after the last.
  const [editing, setEditing] = useState<number>()
  const done = () => setEditing(undefined)

  return (
    <div className="panel outputs">
      {list.map((output, i) =>
        editing === i ? (
          <OutputForm key={i} index={i} old={output.json} onDone={done} />
        ) : (
          <OutputRow
            key={i}
            index={i}
            output={output}
            {...(!overridden && { onEdit: () => setEditing(i) })}
          />
        ),
      )}
      {editing === list.length && <OutputForm index={list.length} onDone={done} />}
      {overridden ? (
        <p className="hint">These come from .iridian/local.json, and can be changed there.</p>
      ) : (
        editing !== list.length && (
          <button type="button" onClick={() => setEditing(list.length)}>
            + Add output
          </button>
        )
      )}
    </div>
  )
}

function OutputRow(props: { index: number; output: Output; onEdit?: () => void }) {
  const { index, output, onEdit } = props
  const type = typeNames[output.json.type] ?? output.json.type
  const status =
    output.state === 'connected' ? `Sending ${output.fps} fps` : stateText[output.state]
  return (
    <div className="output">
      <span className={`led ${output.state}`} />
      <div className="output-text">
        <div>
          <strong>{output.name}</strong>
          {output.name !== type && ` ${type}`}
        </div>
        <div className="hint">
          {universesText(output.universes)} → {output.destination}
        </div>
        <div className={output.state === 'failing' ? 'error' : 'hint'}>
          {status}
          {output.error && `: ${output.error}`}
        </div>
      </div>
      <label className="switch">
        <input
          type="checkbox"
          checked={output.enabled}
          onChange={(e) => setOutputEnabled(index, output.json, e.target.checked)}
        />
        On
      </label>
      {onEdit && (
        <button type="button" onClick={onEdit} aria-label={`Edit ${output.name}`}>
          Edit
        </button>
      )}
    </div>
  )
}

/** Such as "Universes 1–4, 7". */
function universesText(universes: number[]) {
  const ranges: [number, number][] = []
  for (const universe of universes) {
    const last = ranges.at(-1)
    if (last && last[1] === universe - 1) last[1] = universe
    else ranges.push([universe, universe])
  }
  const text = ranges.map(([from, to]) => (from === to ? `${from}` : `${from}–${to}`)).join(', ')
  return `${universes.length === 1 ? 'Universe' : 'Universes'} ${text}`
}

interface Field {
  key: string
  label: string
  placeholder?: string
  type?: 'number' | 'checkbox'
}

const commonFields: Field[] = [{ key: 'name', label: 'Name' }]

const networkFields: Field[] = [
  { key: 'interface', label: 'Network interface', placeholder: 'automatic' },
  { key: 'port', label: 'Port', type: 'number', placeholder: 'standard' },
]

const usbFields: Field[] = [{ key: 'device', label: 'Serial number', placeholder: 'auto' }]

const fields: Record<string, Field[]> = {
  artnet: [
    { key: 'host', label: 'IP address', placeholder: 'broadcast' },
    {
      key: 'artnetUniverse',
      label: 'First Art-Net universe',
      type: 'number',
      placeholder: 'universe − 1',
    },
    { key: 'sync', label: 'Send ArtSync', type: 'checkbox' },
    ...networkFields,
  ],
  sacn: [
    { key: 'host', label: 'IP address', placeholder: 'multicast' },
    { key: 'priority', label: 'Priority', type: 'number', placeholder: '100' },
    { key: 'sourceName', label: 'Source name', placeholder: 'name of the show' },
    { key: 'syncUniverse', label: 'Sync universe', type: 'number', placeholder: 'none' },
    ...networkFields,
  ],
  'enttec-pro': usbFields,
  dmxking: usbFields,
  eurolite: usbFields,
  'open-dmx': usbFields,
}

const fieldsFor = (type: string) => [...commonFields, ...(fields[type] ?? usbFields)]

/** What the form starts with: every value as text. */
function valuesOf(output: OutputConfig | undefined) {
  const values: Record<string, string> = { type: 'artnet', universes: '1' }
  for (const [key, value] of Object.entries(output ?? {})) {
    values[key] = Array.isArray(value) ? value.join(', ') : String(value)
  }
  if (output?.universe !== undefined) values.universes = String(output.universe)
  if (output?.startUniverse !== undefined) values.artnetUniverse = String(output.startUniverse)
  return values
}

/** The output as it goes in the manifest. Keeps the order of the old one's keys. */
function configOf(values: Record<string, string>, old: OutputConfig | undefined): OutputConfig {
  const type = values.type ?? ''
  const config: OutputConfig = { ...old, type }
  const set = (key: string, value: unknown) => {
    if (value === undefined) delete config[key]
    else config[key] = value
  }
  for (const key of Object.keys(config)) {
    const known = ['type', 'enabled', 'universe', 'universes', 'startUniverse']
    const inForm = fieldsFor(type).some((field) => field.key === key)
    // Such as the priority, after changing sACN to Art-Net.
    if (!known.includes(key) && !inForm) set(key, undefined)
  }

  const universes = values.universes?.trim() ?? ''
  const single = /^\d+$/.test(universes)
  set('universe', single ? Number(universes) : undefined)
  const list = old && Array.isArray(old.universes) ? old.universes.join(', ') : undefined
  if (universes !== list) set('universes', single ? undefined : universes)
  for (const field of fieldsFor(type)) {
    const text = values[field.key]?.trim() ?? ''
    if (field.type === 'checkbox') set(field.key, text === 'true' ? true : undefined)
    else if (text === '') set(field.key, undefined)
    else set(field.key, field.type === 'number' ? Number(text) : text)
  }
  // Art-Net calls it something else if there are several.
  const first = config.artnetUniverse
  set('startUniverse', type === 'artnet' && !single ? first : undefined)
  if (!single) set('artnetUniverse', undefined)
  return config
}

function OutputForm(props: { index: number; old?: OutputConfig; onDone: () => void }) {
  const { index, old, onDone } = props
  const nodes = useCore((core) => core.outputs.nodes)
  const [values, setValues] = useState(() => valuesOf(old))
  const [error, setError] = useState<string>()
  const set = (key: string, value: string) => setValues((all) => ({ ...all, [key]: value }))
  const type = values.type ?? ''

  const save = (config: OutputConfig | null) => {
    editOutput(index, old ?? null, config).then(onDone, (e: unknown) => setError(String(e)))
  }

  return (
    <form
      className="output-form"
      onSubmit={(event) => {
        event.preventDefault()
        save(configOf(values, old))
      }}
    >
      <label>
        Type
        <select value={type} onChange={(e) => set('type', e.target.value)}>
          {Object.entries(typeNames)
            .filter(([id]) => id in fields || id === old?.type)
            .map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
        </select>
      </label>
      <label>
        Universes
        <input
          value={values.universes ?? ''}
          placeholder="1-4, 7"
          onChange={(e) => set('universes', e.target.value)}
        />
      </label>
      {fieldsFor(type).map((field) => (
        <label key={field.key}>
          {field.label}
          {field.type === 'checkbox' ? (
            <input
              type="checkbox"
              checked={values[field.key] === 'true'}
              onChange={(e) => set(field.key, String(e.target.checked))}
            />
          ) : (
            <input
              type={field.type ?? 'text'}
              value={values[field.key] ?? ''}
              placeholder={field.placeholder}
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              {...(field.key === 'host' && type === 'artnet' && { list: 'artnet-nodes' })}
              onChange={(e) => set(field.key, e.target.value)}
            />
          )}
        </label>
      ))}
      <datalist id="artnet-nodes">
        {nodes.map((node) => (
          <option key={node.ip} value={node.ip}>
            {node.name}
          </option>
        ))}
      </datalist>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button type="submit" className="primary">
          {old ? 'Save' : 'Add'}
        </button>
        <button type="button" onClick={onDone}>
          Cancel
        </button>
        {old && (
          <button type="button" className="remove" onClick={() => save(null)}>
            Remove
          </button>
        )}
      </div>
    </form>
  )
}
