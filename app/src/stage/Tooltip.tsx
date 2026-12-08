import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { type AttributeValue, partValues, patchText, useRig } from '../core'
import type { Hovered } from './view'

/** How often values are updated, in milliseconds. */
const INTERVAL = 100
/** How far it is from the pointer, in points. */
const DISTANCE = 14

/** Says what is pointed at, and what it does. */
export function Tooltip({ hovered }: { hovered: Hovered }) {
  const { id, x, y } = hovered
  const fixture = useRig().fixtures.find((fixture) => fixture.id === id)
  const values = useValues(id)
  const element = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const tooltip = element.current
    const around = tooltip?.parentElement
    if (!tooltip || !around) return
    const left = beside(x, tooltip.offsetWidth, around.clientWidth)
    const top = beside(y, tooltip.offsetHeight, around.clientHeight)
    tooltip.style.translate = `${left}px ${top}px`
  })
  if (!fixture) return null
  const { name, kind } = fixture
  return (
    <div ref={element} className="stage-tooltip" role="tooltip">
      <strong>{name || id}</strong> {name && name !== id && <span className="hint">{id}</span>}
      <div className="hint">
        {kind}, {patchText(fixture)}
      </div>
      <dl>
        {Object.entries(values).map(([attribute, value]) => (
          <div key={attribute}>
            <dt>{attribute}</dt>
            <dd>
              <Value attribute={attribute} value={value} />
            </dd>
          </div>
        ))}
      </dl>
    </div>
  )
}

/** What a fixture is sent. */
function useValues(id: string) {
  const [values, setValues] = useState<{ of: string; values: Record<string, AttributeValue> }>()
  useEffect(() => {
    let current = true
    let timer: number | undefined
    // One at a time, however long they take.
    const update = async () => {
      const values = await partValues(id)
      if (!current) return
      setValues({ of: id, values })
      timer = window.setTimeout(update, INTERVAL)
    }
    void update()
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [id])
  return values?.of === id ? values.values : {}
}

/** Where it starts: after a place if there is room, or before it. */
function beside(at: number, size: number, room: number) {
  const after = at + DISTANCE
  return after + size <= room ? after : Math.max(at - DISTANCE - size, 0)
}

function Value({ attribute, value }: { attribute: string; value: AttributeValue }) {
  if (typeof value === 'string') return value
  if (typeof value === 'object') {
    const { red, green, blue } = value
    const background = `color(srgb-linear ${red} ${green} ${blue})`
    return <span className="stage-swatch" style={{ background }} />
  }
  if (attribute === 'strobe') return `${value.toFixed(1)} Hz`
  if (['pan', 'tilt', 'zoom'].includes(attribute)) return `${value.toFixed(1)}°`
  return `${Math.round(value * 100)}%`
}
