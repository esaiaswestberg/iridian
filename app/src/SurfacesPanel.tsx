import { type CSSProperties, useState } from 'react'
import { Button, ColorPicker, Encoder, Fader, Select, XY } from './controls'
import { type ControlInfo, type Surface, useSurfaces } from './surfaces'

export function SurfacesPanel() {
  const surfaces = useSurfaces()
  const [selected, setSelected] = useState<string>()
  const current = surfaces.find(({ name }) => name === selected) ?? surfaces[0]
  if (!current) {
    return (
      <div className="placeholder">
        The show has no surfaces. Add one with surface(&apos;Main&apos;)
      </div>
    )
  }
  return (
    <div className="surfaces">
      <div className="surface-tabs" role="tablist">
        {surfaces.map(({ name, color }) => (
          <button
            key={name}
            type="button"
            role="tab"
            aria-selected={name === current.name}
            style={accent(color)}
            onClick={() => setSelected(name)}
          >
            {name}
          </button>
        ))}
      </div>
      <SurfaceGrid key={current.name} surface={current} />
    </div>
  )
}

function accent(color: string | null) {
  return (color === null ? {} : { '--accent': color }) as CSSProperties
}

function SurfaceGrid({ surface }: { surface: Surface }) {
  const { name, grid, color, controls } = surface
  const [columns, rows] = grid
  return (
    <div
      className="surface"
      role="tabpanel"
      aria-label={name}
      style={{
        ...accent(color),
        gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
        gridTemplateRows: `repeat(${rows}, minmax(0, 1fr))`,
      }}
    >
      {controls.map((control) => (
        <div
          // Stays the same when the code changes, so that it can be held meanwhile.
          key={control.kind.type === 'label' ? control.number : `:${control.id}`}
          className={`control ${control.kind.type}`}
          style={{
            gridColumn: `${control.at[0] + 1} / span ${control.size[0]}`,
            gridRow: `${control.at[1] + 1} / span ${control.size[1]}`,
          }}
        >
          <ControlContent surface={name} control={control} />
        </div>
      ))}
    </div>
  )
}

function ControlContent({ surface, control }: { surface: string; control: ControlInfo }) {
  switch (control.kind.type) {
    case 'label':
      return control.label
    case 'fader':
      return <Fader surface={surface} control={control} kind={control.kind} />
    case 'encoder':
      return <Encoder surface={surface} control={control} kind={control.kind} />
    case 'button':
      return <Button surface={surface} control={control} kind={control.kind} />
    case 'xy':
      return <XY surface={surface} control={control} kind={control.kind} />
    case 'colorPicker':
      return <ColorPicker surface={surface} control={control} kind={control.kind} />
    case 'select':
      return <Select surface={surface} control={control} kind={control.kind} />
  }
}
