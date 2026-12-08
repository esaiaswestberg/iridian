import type { IDockviewPanelProps } from 'dockview-react'
import { type MouseEvent, useEffect, useState } from 'react'
import {
  type Fixture,
  type FixtureValues,
  fixtureValues,
  type Group,
  patchText,
  select,
  selectMore,
  toggleSelected,
  useRig,
  useSelection,
} from './core'
import { openLocation } from './editor/location'

/** How often values are updated, in milliseconds. */
const INTERVAL = 100

const columns = {
  id: 'Fixture',
  dimmer: 'Dimmer',
  color: 'Colour',
  kind: 'Type',
  mode: 'Mode',
  patch: 'Patch',
  position: 'Position',
  tags: 'Tags',
  others: 'Other values',
}

type Column = keyof typeof columns

/** By what a column can be sorted. Live values cannot, as rows would jump around. */
const sortKeys: Partial<Record<Column, (fixture: Fixture) => (number | string)[]>> = {
  id: (f) => [f.name || f.id],
  kind: (f) => [f.kind],
  mode: (f) => [f.mode],
  patch: (f) => [f.universe, f.address],
  position: (f) => f.position,
  tags: (f) => [f.tags.join(', ')],
}

const collator = new Intl.Collator(undefined, { numeric: true })

function compare(a: (number | string)[], b: (number | string)[]) {
  for (const [i, x] of a.entries()) {
    const y = b[i] ?? ''
    const order =
      typeof x === 'number' && typeof y === 'number' ? x - y : collator.compare(`${x}`, `${y}`)
    if (order !== 0) return order
  }
  return 0
}

export function FixturesPanel({ api }: IDockviewPanelProps) {
  const { fixtures, groups } = useRig()
  const values = useValues(api)
  const [filter, setFilter] = useState('')
  const [groupName, setGroupName] = useState<string>()
  const selection = useSelection()
  // Where ⇧-click starts from.
  const [from, setFrom] = useState<string>()
  const [sort, setSort] = useState<{ by: Column; reversed: boolean }>()

  if (fixtures.length === 0) return <div className="placeholder">The show has no fixtures</div>

  const group = groups.find((g) => g.name === groupName)
  const members = group && new Set(group.members.map((member) => member.fixture))
  const words = filter.toLowerCase().split(/\s+/)
  // Values come in the order of the code.
  const rows = fixtures
    .map((fixture, index) => ({ fixture, index }))
    .filter(({ fixture }) => !members || members.has(fixture.id))
    .filter(({ fixture }) => words.every((word) => searchText(fixture).includes(word)))
  const key = sort && sortKeys[sort.by]
  if (key) {
    rows.sort((a, b) => compare(key(a.fixture), key(b.fixture)) * (sort.reversed ? -1 : 1))
  }

  const sortBy = (by: Column) => {
    // The third click restores the order of the code.
    if (sort?.by !== by) setSort({ by, reversed: false })
    else setSort(sort.reversed ? undefined : { by, reversed: true })
  }

  const click = (e: MouseEvent, id: string) => {
    const ids = rows.map(({ fixture }) => fixture.id)
    const [start, end] = [ids.indexOf(from ?? ''), ids.indexOf(id)]
    if (e.shiftKey && start >= 0) {
      selectMore(ids.slice(Math.min(start, end), Math.max(start, end) + 1))
      return
    }
    setFrom(id)
    if (e.metaKey || e.ctrlKey) toggleSelected([id])
    else select([id])
  }

  return (
    <div className="fixtures">
      {groups.length > 0 && (
        <nav className="groups" aria-label="Groups">
          <button type="button" aria-pressed={!group} onClick={() => setGroupName(undefined)}>
            All fixtures
          </button>
          {groups.map((g) => (
            <GroupItem
              key={g.name}
              group={g}
              selected={g === group}
              onSelect={() => setGroupName(g.name)}
            />
          ))}
        </nav>
      )}
      <div className="fixtures-main">
        <div className="log-controls">
          <input
            type="search"
            placeholder="Filter by name, type, mode, tag or patch"
            aria-label="Filter"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          <span className="hint">
            {rows.length === fixtures.length
              ? `${fixtures.length} fixtures`
              : `${rows.length} of ${fixtures.length} fixtures`}
          </span>
        </div>
        <div className="fixtures-table">
          <table>
            <thead>
              <tr>
                {(Object.keys(columns) as Column[]).map((column) => (
                  <th
                    key={column}
                    aria-sort={
                      sort?.by !== column ? 'none' : sort.reversed ? 'descending' : 'ascending'
                    }
                  >
                    {sortKeys[column] ? (
                      <button type="button" onClick={() => sortBy(column)}>
                        {columns[column]}
                        {sort?.by === column && (sort.reversed ? ' ↓' : ' ↑')}
                      </button>
                    ) : (
                      columns[column]
                    )}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map(({ fixture, index }) => (
                <Row
                  key={fixture.id}
                  fixture={fixture}
                  values={values[index]}
                  selected={fixture.parts.some((part) => selection.includes(part.name))}
                  onClick={(e) => click(e, fixture.id)}
                />
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  )
}

/** The values of all fixtures, while the panel can be seen. */
function useValues(api: IDockviewPanelProps['api']) {
  const [values, setValues] = useState<FixtureValues[]>([])
  const [visible, setVisible] = useState(api.isVisible)
  useEffect(() => {
    const listener = api.onDidVisibilityChange((event) => setVisible(event.isVisible))
    return () => listener.dispose()
  }, [api])
  useEffect(() => {
    if (!visible) return
    let timer: number | undefined
    let current = true
    // One at a time, however long they take.
    const update = async () => {
      const next = await fixtureValues()
      if (!current) return
      setValues(next)
      timer = window.setTimeout(update, INTERVAL)
    }
    void update()
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [visible])
  return values
}

function GroupItem(props: { group: Group; selected: boolean; onSelect: () => void }) {
  const { group, selected, onSelect } = props
  const { location } = group
  return (
    <details>
      <summary>
        <button type="button" aria-pressed={selected} onClick={onSelect}>
          {group.name} <span className="hint">{group.members.length}</span>
        </button>
        {location && (
          <button
            type="button"
            className="log-location"
            aria-label={`Show the code of ${group.name}`}
            onClick={() => openLocation(location)}
          >
            {'</>'}
          </button>
        )}
      </summary>
      <ul>
        {group.members.map((member, i) => (
          <li key={i}>{member.name}</li>
        ))}
      </ul>
    </details>
  )
}

function searchText(fixture: Fixture) {
  const { id, name, kind, mode, tags } = fixture
  return [id, name, kind, mode, ...tags, patchText(fixture)].join(' ').toLowerCase()
}

function Row(props: {
  fixture: Fixture
  values: FixtureValues | undefined
  selected: boolean
  onClick: (e: MouseEvent) => void
}) {
  const { fixture, values, selected, onClick } = props
  const { id, name, location } = fixture
  const label = (
    <>
      {name || id} {name && name !== id && <span className="hint">{id}</span>}
    </>
  )
  return (
    <tr aria-selected={selected} onClick={onClick}>
      <td>
        {location ? (
          <button
            type="button"
            title={`${location.file}:${location.line}`}
            onClick={(e) => {
              e.stopPropagation()
              openLocation(location)
            }}
          >
            {label}
          </button>
        ) : (
          label
        )}
      </td>
      <td className="level" style={{ '--level': values?.dimmer?.[1] ?? 0 } as React.CSSProperties}>
        {values?.dimmer ? dimmerText(values.dimmer) : <span className="hint">–</span>}
      </td>
      <td>
        <span className="swatches">
          {values?.colors.map((color, i) => (
            <span key={i} title={color} style={{ background: color }} />
          ))}
        </span>
      </td>
      <td>{fixture.kind}</td>
      <td>{fixture.mode}</td>
      <td>{patchText(fixture)}</td>
      <td>{fixture.position.map((metres) => Number(metres.toFixed(2))).join(', ')}</td>
      <td>{fixture.tags.join(', ')}</td>
      <td>{values?.others.map(([attribute, text]) => `${attribute} ${text}`).join(', ')}</td>
    </tr>
  )
}

function dimmerText([low, high]: [number, number]) {
  const percent = (level: number) => Math.round(level * 100)
  const [from, to] = [percent(low), percent(high)]
  return from === to ? `${to}%` : `${from}–${to}%`
}
