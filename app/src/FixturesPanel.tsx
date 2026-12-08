import type { IDockviewPanelProps } from 'dockview-react'
import { type MouseEvent, type ReactNode, useEffect, useMemo, useState } from 'react'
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

/** How many rows are drawn above and below those in view, at least. */
const MARGIN = 10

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

/** The text of columns that can be wider than their heading. */
const texts: Partial<Record<Column, (fixture: Fixture) => string>> = {
  id: ({ id, name }) => (name && name !== id ? `${name} ${id}` : id),
  kind: (f) => f.kind,
  mode: (f) => f.mode,
  patch: patchText,
  position: positionText,
  tags: tagsText,
}

interface RowOf {
  fixture: Fixture
  /** Where it is in the code, which is the order of values. */
  index: number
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
  const rows: RowOf[] = fixtures
    .map((fixture, index) => ({ fixture, index }))
    .filter(({ fixture }) => !members || members.has(fixture.id))
    .filter(({ fixture }) => words.every((word) => searchText(fixture).includes(word)))
  const key = sort && sortKeys[sort.by]
  if (key) {
    rows.sort((a, b) => compare(key(a.fixture), key(b.fixture)) * (sort.reversed ? -1 : 1))
  }

  const selected = new Set(selection)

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
        <Table
          api={api}
          rows={rows}
          isSelected={({ parts }) => parts.some((part) => selected.has(part.name))}
          onClick={click}
          heading={(column) => (
            <th
              key={column}
              aria-sort={sort?.by !== column ? 'none' : sort.reversed ? 'descending' : 'ascending'}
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
          )}
        />
      </div>
    </div>
  )
}

/** Has only the rows in view, as there can be thousands, and their values change all the time. */
function Table(props: {
  api: IDockviewPanelProps['api']
  rows: RowOf[]
  isSelected: (fixture: Fixture) => boolean
  onClick: (e: MouseEvent, id: string) => void
  heading: (column: Column) => ReactNode
}) {
  const { api, rows, isSelected, onClick, heading } = props
  const values = useValues(api)
  const [box, setBox] = useState<HTMLElement | null>(null)
  const { first, count, height } = useRowsInView(box)

  const start = Math.max(0, Math.min(first, rows.length - count))
  const shown = rows.slice(start, start + count)
  const after = rows.length - start - shown.length

  // Columns are as wide as if all rows were there, so that they don't move while scrolling.
  const widest = useMemo(() => {
    const of = (text: (fixture: Fixture) => string) => longest(rows.map((row) => text(row.fixture)))
    return Object.fromEntries(Object.entries(texts).map(([column, text]) => [column, of(text)]))
  }, [rows])
  const widestOthers = longest(rows.map(({ index }) => othersText(values[index])))

  return (
    <div ref={setBox} className="fixtures-table">
      <table aria-rowcount={rows.length + 1}>
        <thead>
          <tr aria-rowindex={1}>{(Object.keys(columns) as Column[]).map(heading)}</tr>
          <tr className="fixtures-widths" aria-hidden>
            {(Object.keys(columns) as Column[]).map((column) => (
              <td key={column}>
                <div>{column === 'others' ? widestOthers : widest[column]}</div>
              </td>
            ))}
          </tr>
        </thead>
        <tbody>
          <Space height={start * height} />
          {shown.map(({ fixture, index }, i) => (
            <Row
              key={fixture.id}
              number={start + i + 2}
              fixture={fixture}
              values={values[index]}
              selected={isSelected(fixture)}
              onClick={(e) => onClick(e, fixture.id)}
            />
          ))}
          <Space height={after * height} />
        </tbody>
      </table>
    </div>
  )
}

/** In place of rows that are not in view. */
function Space({ height }: { height: number }) {
  if (height === 0) return null
  return (
    <tr className="fixtures-space" aria-hidden>
      <td colSpan={Object.keys(columns).length} style={{ height }} />
    </tr>
  )
}

/** Which rows of a table are in view, and how high each is. */
function useRowsInView(box: HTMLElement | null) {
  const [view, setView] = useState({ first: 0, count: 50, height: 26 })
  useEffect(() => {
    if (!box) return
    const update = () => {
      setView((last) => {
        const row = box.querySelector('tbody tr[aria-selected]')
        // It is 0 while the panel is hidden.
        const height = row?.getBoundingClientRect().height || last.height
        // In steps, so that scrolling a little changes nothing.
        const first = Math.floor(box.scrollTop / height / MARGIN) * MARGIN - MARGIN
        const count = Math.ceil(box.clientHeight / height / MARGIN) * MARGIN + 3 * MARGIN
        const same = last.first === first && last.count === count && last.height === height
        return same ? last : { first, count, height }
      })
    }
    const observer = new ResizeObserver(update)
    observer.observe(box)
    box.addEventListener('scroll', update, { passive: true })
    return () => {
      observer.disconnect()
      box.removeEventListener('scroll', update)
    }
  }, [box])
  return view
}

function longest(texts: string[]) {
  return texts.reduce((longest, text) => (text.length > longest.length ? text : longest), '')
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
  /** Among all rows, also those that are not in view. */
  number: number
  fixture: Fixture
  values: FixtureValues | undefined
  selected: boolean
  onClick: (e: MouseEvent) => void
}) {
  const { number, fixture, values, selected, onClick } = props
  const { id, name, location } = fixture
  const label = (
    <>
      {name || id} {name && name !== id && <span className="hint">{id}</span>}
    </>
  )
  return (
    <tr aria-rowindex={number} aria-selected={selected} onClick={onClick}>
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
      <td>{positionText(fixture)}</td>
      <td>{tagsText(fixture)}</td>
      <td>{othersText(values)}</td>
    </tr>
  )
}

function dimmerText([low, high]: [number, number]) {
  const percent = (level: number) => Math.round(level * 100)
  const [from, to] = [percent(low), percent(high)]
  return from === to ? `${to}%` : `${from}–${to}%`
}

function positionText({ position }: Fixture) {
  return position.map((metres) => Number(metres.toFixed(2))).join(', ')
}

function tagsText({ tags }: Fixture) {
  return tags.join(', ')
}

function othersText(values: FixtureValues | undefined) {
  return values?.others.map(([attribute, text]) => `${attribute} ${text}`).join(', ') ?? ''
}
