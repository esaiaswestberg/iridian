import type { IDockviewPanelProps } from 'dockview-react'
import { type FormEvent, useEffect, useState } from 'react'
import { type Fixture, patchText, useRig } from './core'
import { openLocation } from './editor/location'
import { CodeExport } from './ProgrammerPanel'
import {
  type Rdm,
  rdm,
  rdmCode,
  type RdmDevice,
  type RdmOutput,
  type RdmSetting,
  searchRdm,
  tellRdm,
} from './rdm'

/** How often it is updated, in milliseconds. */
const INTERVAL = 250

type Tell = (device: RdmDevice, setting: RdmSetting | null) => void

/** Shows RDM devices next to the patch, and configures them. */
export function RdmPanel({ api }: IDockviewPanelProps) {
  const { outputs, devices, missing } = useRdm(api)
  const { fixtures } = useRig()
  const [code, setCode] = useState<string>()
  const [error, setError] = useState<string>()

  const run = (action: Promise<unknown>) => {
    setError(undefined)
    action.catch((e: unknown) => setError(String(e)))
  }
  const tell: Tell = (device, setting) => run(tellRdm(device, setting))

  if (outputs.length === 0) {
    return (
      <div className="placeholder">
        No output can do RDM. Art-Net, Enttec Pro and DMXking can, and have to be in the project.
      </div>
    )
  }

  const searching = outputs.some((output) => output.searching)
  const unpatched = devices.filter((device) => device.patch.unpatched).length
  const absent = fixtures.filter((fixture) => missing.includes(fixture.id))
  const universes = [...devices, ...absent].map(({ universe }) => universe)
  const sorted = [...new Set(universes)].sort((a, b) => a - b)
  return (
    <div className="panel rdm">
      <header className="buttons">
        <button
          type="button"
          className="primary"
          disabled={searching || !outputs.some((output) => output.enabled)}
          onClick={() => run(searchRdm())}
        >
          {searching ? 'Looking for devices…' : 'Look for devices'}
        </button>
        <button
          type="button"
          disabled={unpatched === 0}
          onClick={() => run(rdmCode().then(setCode))}
        >
          Generate code{unpatched > 0 && ` for ${unpatched} unpatched`}
        </button>
      </header>
      {outputs.map((output, i) => (
        <p key={i} className={output.error && !output.searching ? 'error' : 'hint'}>
          {output.name}: {outputText(output)}
        </p>
      ))}
      {error && <p className="error">{error}</p>}
      {code !== undefined && <CodeExport code={code} onClose={() => setCode(undefined)} />}
      {sorted.map((universe) => (
        <section key={universe}>
          <h3>Universe {universe}</h3>
          {devices
            .filter((device) => device.universe === universe)
            .map((device) => (
              <DeviceRow
                key={device.uid}
                device={device}
                fixture={fixtures.find(({ id }) => id === device.patch.fixture)}
                tell={tell}
              />
            ))}
          {absent
            .filter((fixture) => fixture.universe === universe)
            .map((fixture) => (
              <div key={fixture.id} className="rdm-device">
                <div className="rdm-columns">
                  <span className="hint">No device found. Not all fixtures can do RDM.</span>
                  <FixtureText fixture={fixture} />
                </div>
              </div>
            ))}
        </section>
      ))}
    </div>
  )
}

/** What is known, while the panel can be seen. */
function useRdm(api: IDockviewPanelProps['api']) {
  const [value, setValue] = useState<Rdm>({ outputs: [], devices: [], missing: [] })
  const [visible, setVisible] = useState(api.isVisible)
  useEffect(() => {
    const listener = api.onDidVisibilityChange((event) => setVisible(event.isVisible))
    return () => listener.dispose()
  }, [api])
  useEffect(() => {
    if (!visible) return
    let timer: number | undefined
    let current = true
    let last = ''
    // One at a time, however long they take.
    const update = async () => {
      try {
        const next = await rdm()
        if (!current) return
        const text = JSON.stringify(next)
        if (text !== last) setValue(next)
        last = text
      } catch (error) {
        console.error('Could not get the RDM devices:', error)
      }
      if (current) timer = window.setTimeout(update, INTERVAL)
    }
    void update()
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [visible])
  return value
}

function outputText({ enabled, searching, found, searched, error }: RdmOutput) {
  const devices = `${found} ${found === 1 ? 'device' : 'devices'}`
  if (searching) return found > 0 ? `Looking for devices, ${devices} so far` : 'Looking for devices'
  if (!enabled) return 'Off'
  if (error) return error
  return searched ? `${devices} found` : 'Devices have not been looked for'
}

function DeviceRow(props: { device: RdmDevice; fixture: Fixture | undefined; tell: Tell }) {
  const { device, fixture, tell } = props
  const { uid, label, model, manufacturer, messages, patch, problem } = device
  const [open, setOpen] = useState(false)
  const name = label || model || uid
  const type = [manufacturer, label ? model : ''].filter(Boolean).join(' ')
  const attention = device.sensors.filter((sensor) => sensor.abnormal)
  return (
    <div className="rdm-device">
      <div className="rdm-columns">
        <button
          type="button"
          className="rdm-name"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {open ? '▾' : '▸'} <strong>{name}</strong> <span className="hint">{type}</span>
          <div className="hint">{channelsText(device)}</div>
        </button>
        {fixture ? (
          <FixtureText fixture={fixture} />
        ) : (
          <span className="hint">{patch.unpatched && 'Not patched'}</span>
        )}
        <button
          type="button"
          aria-pressed={device.identifying}
          disabled={device.busy}
          title="Has the device show where it is, for example by flashing"
          onClick={() => tell(device, { type: 'identify', value: !device.identifying })}
        >
          Identify
        </button>
      </div>
      {problem && <p className="error">The last request failed: {problem}</p>}
      {patch.problems
        // That is in the column of the patch already.
        .filter(() => !patch.unpatched)
        .map(({ text, fix }) => (
          <p key={text} className="warning">
            {text}{' '}
            {fix && (
              <button type="button" disabled={device.busy} onClick={() => tell(device, fix[1])}>
                {fix[0]}
              </button>
            )}
          </p>
        ))}
      {messages.map(({ severity, text }) => (
        <p key={text} className={severity === 'advisory' ? 'hint' : severity}>
          {text}
        </p>
      ))}
      {!open &&
        attention.map((sensor, i) => (
          <p key={i} className="warning">
            {sensor.name || 'Sensor'}: {sensorText(sensor)}
          </p>
        ))}
      {open && <Details device={device} tell={tell} />}
    </div>
  )
}

/** A fixture as it is patched. */
function FixtureText({ fixture }: { fixture: Fixture }) {
  const { id, name, kind, mode, location } = fixture
  const label = name || id
  return (
    <div className="rdm-fixture">
      {location ? (
        <button
          type="button"
          title={`${location.file}:${location.line}`}
          onClick={() => openLocation(location)}
        >
          {label}
        </button>
      ) : (
        label
      )}
      <div className="hint">
        {patchText(fixture)} · {kind}, {mode}
      </div>
    </div>
  )
}

function Details({ device, tell }: { device: RdmDevice; tell: Tell }) {
  const { address, busy, label, personality, personalities, sensors } = device
  const facts: [string, string | null][] = [
    ['Id', device.uid],
    ['Software', device.software || null],
    ['On for', hoursText(device.hours)],
    ['Lamp on for', hoursText(device.lampHours)],
  ]
  return (
    <div className="rdm-details">
      {device.footprint > 0 && (
        <Field
          // Starts over once the device has another.
          key={`address ${address}`}
          name="Address"
          value={String(address ?? '')}
          disabled={busy}
          input={{ type: 'number', min: 1, max: 513 - Math.min(device.footprint, 512) }}
          onSet={(value) => tell(device, { type: 'address', value: Number(value) })}
        />
      )}
      {personalities.length > 0 && (
        <Field
          key={`mode ${personality}`}
          name="Mode"
          value={String(personality)}
          disabled={busy}
          options={personalities.map(({ number, name, footprint }) => {
            const text = name || `Mode ${number}`
            return [String(number), footprint === null ? text : `${text} (${footprint} channels)`]
          })}
          onSet={(value) => tell(device, { type: 'personality', value: Number(value) })}
        />
      )}
      {device.known && device.hasLabel && (
        <Field
          key={`label ${label}`}
          name="Label"
          value={label}
          disabled={busy}
          input={{ type: 'text', maxLength: 32 }}
          onSet={(value) => tell(device, { type: 'label', value })}
        />
      )}
      <dl>
        {sensors.map((sensor, i) => (
          <div key={i}>
            <dt>{sensor.name || `Sensor ${i + 1}`}</dt>
            <dd className={sensor.abnormal ? 'warning' : ''}>{sensorText(sensor)}</dd>
          </div>
        ))}
        {facts.map(
          ([name, text]) =>
            text !== null && (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{text}</dd>
              </div>
            ),
        )}
      </dl>
      <button type="button" disabled={busy} onClick={() => tell(device, null)}>
        {busy ? 'Waiting for the device…' : 'Read again'}
      </button>
    </div>
  )
}

/** Something that can be set. Nothing is until the user says so. */
function Field(props: {
  name: string
  value: string
  disabled: boolean
  options?: [value: string, text: string][]
  input?: { type: string; min?: number; max?: number; maxLength?: number }
  onSet: (value: string) => void
}) {
  const { name, value, disabled, options, input, onSet } = props
  const [edited, setEdited] = useState(value)
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (!disabled && edited !== value) onSet(edited)
  }
  return (
    <form className="rdm-field" onSubmit={submit}>
      <label>
        <span>{name}</span>
        {options ? (
          <select value={edited} onChange={(e) => setEdited(e.target.value)}>
            {/* It may be in a mode that it does not have. */}
            {!options.some(([option]) => option === value) && <option value={value} />}
            {options.map(([option, text]) => (
              <option key={option} value={option}>
                {text}
              </option>
            ))}
          </select>
        ) : (
          <input
            {...input}
            required={input?.type === 'number'}
            value={edited}
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            onChange={(e) => setEdited(e.target.value)}
          />
        )}
      </label>
      <button type="submit" disabled={disabled || edited === value}>
        Set
      </button>
    </form>
  )
}

function channelsText(device: RdmDevice) {
  const { known, universe, address, footprint, personality, personalities } = device
  if (!known) return 'It has not said what it is'
  if (footprint === 0) return 'No channels'
  const mode = personalities.find(({ number }) => number === personality)?.name
  const place =
    address === null ? 'No address' : patchText({ universe, address, end: address + footprint - 1 })
  return mode ? `${place} · ${mode}` : place
}

function sensorText({ value, unit }: RdmDevice['sensors'][number]) {
  return value === null ? 'unknown' : `${Number(value.toPrecision(4))} ${unit}`.trim()
}

function hoursText(hours: number | null) {
  return hours === null ? null : `${hours} hours`
}
