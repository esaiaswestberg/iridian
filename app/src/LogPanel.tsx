import { useLayoutEffect, useRef, useState } from 'react'
import { clearLog, type LogLevel, type LogRecord, useLog } from './core'
import { openLocation } from './editor/location'

const levels: LogLevel[] = ['debug', 'info', 'warn', 'error']

const levelNames = {
  debug: 'Everything',
  info: 'Info and above',
  warn: 'Warnings and errors',
  error: 'Errors',
}

export function LogPanel() {
  const records = useLog()
  const [level, setLevel] = useState<LogLevel>('debug')
  const [filter, setFilter] = useState('')
  const list = useRef<HTMLDivElement>(null)
  // Whether to keep showing the newest, as the user has not scrolled up.
  const following = useRef(true)

  const wanted = filter.trim().toLowerCase()
  const shown = records.filter(
    (record) =>
      levels.indexOf(record.level) >= levels.indexOf(level) &&
      `${record.message} ${locationText(record)}`.toLowerCase().includes(wanted),
  )

  useLayoutEffect(() => {
    if (following.current) list.current?.scrollTo({ top: list.current.scrollHeight })
  })
  useLayoutEffect(() => {
    const element = list.current
    if (!element) return
    // The browser forgets the position while the panel is behind another.
    const observer = new ResizeObserver(() => {
      if (following.current) element.scrollTo({ top: element.scrollHeight })
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  return (
    <div className="log">
      <div className="log-controls">
        <select
          aria-label="Level"
          value={level}
          onChange={(e) => setLevel(e.target.value as LogLevel)}
        >
          {levels.map((level) => (
            <option key={level} value={level}>
              {levelNames[level]}
            </option>
          ))}
        </select>
        <input
          type="search"
          placeholder="Filter"
          aria-label="Filter"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <button type="button" onClick={clearLog}>
          Clear
        </button>
      </div>
      <div
        ref={list}
        className="log-list"
        onScroll={({ currentTarget: e }) => {
          // Not when the panel is being hidden.
          if (e.clientHeight > 0) {
            following.current = e.scrollHeight - e.scrollTop - e.clientHeight < 8
          }
        }}
      >
        {shown.map((record) => (
          <Row key={record.number} record={record} />
        ))}
      </div>
    </div>
  )
}

function locationText({ location }: LogRecord) {
  return location ? `${location.file}:${location.line}` : ''
}

const timeFormat = new Intl.DateTimeFormat(undefined, { timeStyle: 'medium' })

function Row({ record }: { record: LogRecord }) {
  const { location } = record
  return (
    <div className={`log-row ${record.level}`}>
      <span className="log-time">{timeFormat.format(record.time)}</span>
      <span className="log-message">{record.message}</span>
      {location && (
        <button type="button" className="log-location" onClick={() => openLocation(location)}>
          {locationText(record)}
        </button>
      )}
    </div>
  )
}
