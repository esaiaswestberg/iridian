import type { IDockviewPanelProps } from 'dockview-react'
import { useEffect, useRef, useState } from 'react'
import { type ChannelOwner, channelOwner, useCore, watchUniverse } from './core'

const CHANNELS = 512

export function DmxMonitor({ api }: IDockviewPanelProps) {
  const universes = useCore((core) => core.universes)
  const [selected, setSelected] = useState<number>()
  const universe = selected !== undefined && universes.includes(selected) ? selected : universes[0]
  const [visible, setVisible] = useState(api.isVisible)
  useEffect(() => {
    const listener = api.onDidVisibilityChange((event) => setVisible(event.isVisible))
    return () => listener.dispose()
  }, [api])

  if (universe === undefined) {
    return <div className="placeholder">The show does not use any universes</div>
  }
  return (
    <div className="dmx">
      <Grid key={universe} universe={universe} active={visible}>
        <select
          aria-label="Universe"
          value={universe}
          onChange={(e) => setSelected(Number(e.target.value))}
        >
          {universes.map((id) => (
            <option key={id} value={id}>
              Universe {id}
            </option>
          ))}
        </select>
      </Grid>
    </div>
  )
}

function Grid(props: { universe: number; active: boolean; children: React.ReactNode }) {
  const { universe, active, children } = props
  const grid = useRef<HTMLDivElement>(null)
  // The channel under the pointer, from 0.
  const [hovered, setHovered] = useState<number>()

  useEffect(() => {
    if (!active) return
    const cells = Array.from(grid.current?.children ?? []) as HTMLElement[]
    const shown = new Array<number>(CHANNELS).fill(-1)
    // Straight to the page, as React would be busy with 512 cells that rarely change.
    return watchUniverse(universe, (values) => {
      values.forEach((value, i) => {
        const cell = cells[i]
        if (!cell?.lastChild || shown[i] === value) return
        shown[i] = value
        cell.lastChild.textContent = String(value)
        cell.style.setProperty('--level', String(value / 255))
        cell.classList.toggle('zero', value === 0)
      })
    })
  }, [universe, active])

  return (
    <>
      <div className="dmx-header">
        {children}
        {hovered !== undefined && <Owner universe={universe} channel={hovered} />}
      </div>
      <div
        ref={grid}
        className="dmx-grid"
        onPointerOver={(event) => {
          const cell = (event.target as HTMLElement).closest<HTMLElement>('[data-channel]')
          setHovered(cell ? Number(cell.dataset.channel) : undefined)
        }}
        onPointerLeave={() => setHovered(undefined)}
      >
        {Array.from({ length: CHANNELS }, (_, i) => (
          <div key={i} className="dmx-cell" data-channel={i}>
            <small>{i + 1}</small>
            <span />
          </div>
        ))}
      </div>
    </>
  )
}

/** Says which fixture uses a channel. */
function Owner({ universe, channel }: { universe: number; channel: number }) {
  const [owner, setOwner] = useState<ChannelOwner | null>(null)
  useEffect(() => {
    let current = true
    channelOwner(universe, channel).then(
      (owner) => current && setOwner(owner),
      () => current && setOwner(null),
    )
    return () => {
      current = false
    }
  }, [universe, channel])

  return (
    <span>
      Channel {channel + 1}:{' '}
      {owner ? (
        <>
          <strong>{owner.fixture}</strong> {owner.attribute ?? owner.channel}
          <span className="hint">
            {' '}
            {owner.attribute && owner.channel !== owner.attribute && `${owner.channel}, `}
            {owner.position} of {owner.footprint}
          </span>
        </>
      ) : (
        <span className="hint">not used by a fixture</span>
      )}
    </span>
  )
}
